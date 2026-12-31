//! Short-lived handoff between the host and a live page on this origin.
//! No tab identities, titles or navigation requests are persisted.
use super::*;
use tokio::{sync::watch, time::timeout};

#[derive(Default)]
enum State {
    #[default]
    Idle,
    Probe(String),
    Ready(String),
    Done(String, String),
    Stopped,
}

#[derive(Clone, Default)]
pub struct Tabs(watch::Sender<State>);

impl Tabs {
    pub fn stopped(&self) -> bool {
        matches!(*self.0.borrow(), State::Stopped)
    }

    pub fn stop(&self) {
        self.0.send_replace(State::Stopped);
    }

    pub async fn wait(&self) -> Result<Value> {
        let mut rx = self.0.subscribe();
        let next = rx.wait_for(|s| matches!(s, State::Probe(_) | State::Stopped));
        let result = match timeout(Duration::from_secs(15), next).await {
            Ok(Ok(s)) => match &*s {
                State::Probe(id) => json!({"probe":id, "tab":&random_id()?[..12]}),
                _ => json!({"stop":true}),
            },
            _ => Value::Null,
        };
        Ok(result)
    }

    pub async fn find(&self, opening: bool) -> Result<Value> {
        // A short grace period covers the interval between two page requests.
        let millis = if opening || self.0.receiver_count() > 0 {
            1000
        } else {
            100
        };
        let mut rx = self.0.subscribe();
        let id = random_id()?;
        if !self.0.send_if_modified(|s| {
            if matches!(s, State::Stopped) {
                return false;
            }
            *s = State::Probe(id.clone());
            true
        }) {
            return Ok(Value::Null);
        }
        let next = rx.wait_for(|s| !matches!(s, State::Probe(v) if v == &id));
        let found = match timeout(Duration::from_millis(millis), next).await {
            Ok(Ok(s)) => match &*s {
                State::Ready(tab) => json!(tab),
                _ => Value::Null,
            },
            _ => Value::Null,
        };
        if found.is_null() {
            self.0.send_if_modified(|s| {
                if !matches!(s, State::Probe(v) if v == &id) {
                    return false;
                }
                *s = State::Idle;
                true
            });
        }
        Ok(found)
    }

    pub async fn ready(&self, probe: &str, tab: &str) -> Value {
        let mut rx = self.0.subscribe();
        if tab.len() != 12
            || !tab.bytes().all(|b| b.is_ascii_hexdigit())
            || !self.0.send_if_modified(|s| {
                if !matches!(s, State::Probe(id) if id == probe) {
                    return false;
                }
                *s = State::Ready(tab.to_owned());
                true
            })
        {
            return Value::Null;
        }
        let next = rx.wait_for(|s| !matches!(s, State::Ready(id) if id == tab));
        let result = match timeout(Duration::from_secs(4), next).await {
            Ok(Ok(s)) => match &*s {
                State::Done(id, section) if id == tab => json!(section),
                _ => Value::Null,
            },
            _ => Value::Null,
        };
        result
    }

    pub fn finish(&self, tab: &str, section: &str) -> Value {
        json!(
            matches!(
                section,
                "" | "keyboard-overview"
                    | "monitor-overview"
                    | "monitor-apps"
                    | "writing-history"
                    | "sound-overview"
                    | "activity-storage"
                    | "clipboard-overview"
            ) && self.0.send_if_modified(|s| {
                if !matches!(s, State::Ready(id) if id == tab) {
                    return false;
                }
                *s = State::Done(tab.to_owned(), section.to_owned());
                true
            })
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn routes_belong_to_one_listener() {
        let old = Tabs::default();
        let current = Tabs::default();
        let id = "abcdef012345";
        old.0.send_replace(State::Ready(id.into()));
        old.stop();
        assert!(old.stopped());
        assert!(old.find(true).await.unwrap().is_null());
        for route in ["writing-history", "sound-overview", "activity-storage"] {
            current.0.send_replace(State::Ready(id.into()));
            assert_eq!(old.finish(id, route), false);
            assert_eq!(current.finish(id, route), true);
        }
    }

    #[tokio::test]
    async fn one_recipient_and_no_stale_navigation() {
        let tabs = Tabs::default();
        assert!(tabs.find(false).await.unwrap().is_null());
        let both = std::sync::Arc::new(tokio::sync::Barrier::new(2));
        let listener = |tabs: Tabs| {
            let both = both.clone();
            tokio::spawn(async move {
                let ticket = tabs.wait().await.unwrap();
                both.wait().await;
                let probe = ticket["probe"].as_str().unwrap();
                let id = ticket["tab"].as_str().unwrap();
                tabs.ready(probe, id).await
            })
        };
        let first = listener(tabs.clone());
        let second = listener(tabs.clone());
        while tabs.0.receiver_count() < 2 {
            tokio::task::yield_now().await;
        }
        let id = tabs.find(false).await.unwrap();
        let id = id.as_str().unwrap();
        assert_eq!(tabs.finish("wrong", "monitor-apps"), false);
        assert_eq!(tabs.finish(id, "unknown"), false);
        assert_eq!(tabs.finish(id, "monitor-apps"), true);
        assert_eq!(tabs.finish(id, "keyboard-overview"), false);
        let results = [first.await.unwrap(), second.await.unwrap()];
        assert!(results.contains(&Value::Null) && results.contains(&json!("monitor-apps")));
        tabs.stop();
        assert_eq!(tabs.wait().await.unwrap()["stop"], true);
    }
}
