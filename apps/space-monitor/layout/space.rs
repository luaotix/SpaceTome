//! Reserve space before the next centred button displaces a full page.
//! The first actual tray icon is our fixed anchor, not TrayNotifyWnd.
use super::*;
use space_monitor_core::config::Spacing;
use space_monitor_win::xaml::{Connection, Fault, LeaseFailure, Margin, MAX_GAP};
use std::thread::JoinHandle;

type Host = (HWND, HWND, i32, i32);
#[derive(Default)]
pub(super) struct Space {
    host: Option<Host>,
    opening: Option<JoinHandle<Result<Connection, Fault>>>,
    lease: Option<Margin>,
    requested: i32,
    applied: i32,
    changed: Option<Instant>,
    blocked: Option<Instant>,
    candidate: Option<i32>,
    baseline: Option<i32>,
    last_good: Option<ValidUntil>,
    changes: std::collections::VecDeque<Instant>,
    reported: Option<Fault>,
    reason: Spacing,
    pub(super) warning: Option<&'static str>,
}

impl Bar {
    pub(super) fn padding_limit(self) -> i32 {
        // Reject a missing first icon (a whole button is not padding).
        (20 * self.dpi + 48) / 96
    }
    pub(super) fn target(self, edge: i32, icons: i32, applied: i32, c: &Settings) -> i32 {
        if c.place != 0
            || !c.auto_space
            || self.width < (38 * self.dpi + 48) / 96
            || self.width >= self.height
            || self.start < 0
            || edge < self.start_end
            || edge > self.tray
            || icons < self.tray
            || icons > self.height
        {
            return 0;
        }
        let pad = (c.gap * self.dpi + 48) / 96;
        let available = icons - edge - 2 * pad;
        let limit = (applied + (self.start - 1).max(0))
            .min(MAX_GAP)
            .min(self.height / 4);
        // Keep the existing compact spacing rule and leave any part of a
        // row that cannot fit to pagination. Rounding must not flap at 1px.
        let Some(minimum) = (1..=c.order.len())
            .rev()
            .map(|n| self.height_for(n, 1, c))
            .find(|&h| h <= available + limit - applied)
        else {
            return 0;
        };
        let extra = minimum - available;
        // A centred group grows by half a button at either end. Use Start
        // as a pitch estimate, not a count of pinned or running apps.
        let centred = (self.height - edge - self.start).abs() <= 1;
        let full = minimum == self.height_for(c.order.len(), 1, c);
        if centred && full {
            let step = (self.start_end - self.start + 1) / 2;
            if available - minimum >= step {
                return 0;
            }
            // Under pressure Explorer already leaves roughly 57 DIPs
            // between the last button and the tray frame (86px at 144 DPI).
            // Seed the margin with the remaining height, including a pixel
            // for rounding. Never treat this estimate as usable space:
            // fit() and subsequent corrections use actual button bounds.
            let native = (57 * self.dpi + 48) / 96 + (icons - self.tray - applied).max(0);
            let reserve = (minimum + 2 * pad + 1 - native).clamp(0, limit);
            if extra <= 0 {
                return reserve;
            }
            return reserve.max((applied + extra + 1).min(limit));
        }
        if applied + extra <= 0 {
            return 0;
        }
        if (-2..=0).contains(&extra) {
            return applied.min(limit);
        }
        (applied + extra + 1).clamp(0, limit)
    }
}

impl Space {
    pub(super) fn requested(&self) -> i32 {
        self.requested
    }
    pub(super) fn connecting(&self) -> bool {
        self.opening.is_some()
    }
    pub(super) fn starting_reserve(&self) -> bool {
        self.requested == 0 && self.candidate.is_some_and(|px| px > 0)
    }
    pub(super) fn has_lease(&self) -> bool {
        self.lease.is_some()
    }
    pub(super) fn reset(&mut self) {
        self.lease = None;
        self.requested = 0;
        self.applied = 0;
        self.changed = None;
        self.baseline = None;
        self.opening = None;
        self.last_good = None;
        self.candidate = None;
    }
    fn suspend(&mut self, now: Instant, reason: Spacing) {
        self.reset();
        self.reason = reason;
        self.changes.clear();
        self.blocked = Some(now + Duration::from_secs(30));
    }
    // Read-only projection of existing leases, observations and backoff.
    pub(super) fn status(&self, now: Instant) -> Spacing {
        if self.blocked.is_some_and(|t| t > now) || self.reason == Spacing::Padding {
            self.reason
        } else if self.settling() {
            Spacing::Adjusting
        } else if self.applied > 0 {
            Spacing::Applied(self.applied)
        } else {
            Spacing::Idle
        }
    }
    pub(super) fn invalidate(&mut self, now: Instant) {
        if let Some(last) = &mut self.last_good {
            last.invalidate(now);
        }
    }
    pub(super) fn verified(&self) -> bool {
        self.last_good.is_some() && self.reason == Spacing::Idle
    }
    pub(super) fn settling(&self) -> bool {
        self.applied != self.requested
            || self.opening.is_some()
            || self.candidate.is_some()
            || self.changed.is_some()
    }
    // Learn the tray's own padding only before a grant. The moving frame
    // includes both that padding and our extra physical pixels.
    fn aligned(&mut self, bar: Bar, icons: i32) -> bool {
        let delta = icons - bar.tray;
        if self.requested == 0 && self.lease.is_none() {
            if !(0..=bar.padding_limit()).contains(&delta) {
                return false;
            }
            if self.baseline != Some(delta) {
                self.baseline = Some(delta);
                self.candidate = None;
            }
        }
        self.baseline
            .is_some_and(|base| (delta - base - self.applied).abs() <= 3)
    }
    pub(super) fn maintain(&mut self, bar: Bar, now: Instant, menu: bool) {
        let host = (bar.hwnd, bar.tray_hwnd, bar.dpi, bar.width);
        if self.host != Some(host) {
            *self = Self {
                host: Some(host),
                ..Self::default()
            };
        }
        if menu {
            self.last_good = Some(ValidUntil::pending(now));
            self.candidate = None;
        }
        if let Some(m) = self.lease.as_mut() {
            match m.poll(bar.hwnd) {
                Ok(0) => {
                    // Acknowledgement and rediscovery have their own timeout.
                    self.applied = 0;
                    self.last_good = Some(ValidUntil::pending(now));
                }
                Ok(_) if self.last_good.is_some_and(|t| t.expired(now)) => {
                    self.suspend(now, Spacing::Unstable)
                }
                Ok(px) => self.applied = px,
                Err(reason) => self.suspend(
                    now,
                    match reason {
                        LeaseFailure::Unconfirmed => Spacing::NoAck,
                        LeaseFailure::MissingGrid => Spacing::MissingGrid,
                        LeaseFailure::MarginChanged => Spacing::MarginChanged,
                        LeaseFailure::MarginRefused => Spacing::MarginRefused,
                    },
                ),
            }
        }
    }
    pub(super) fn observe(
        &mut self,
        bar: Bar,
        c: &Settings,
        edge: i32,
        icons: i32,
        at: Instant,
        now: Instant,
    ) {
        if self.blocked.is_some_and(|t| t > now)
            || self.applied != self.requested
            || self
                .changed
                .is_some_and(|t| at.saturating_duration_since(t) < Duration::from_millis(450))
        {
            return;
        }
        if !self.aligned(bar, icons) {
            self.reason = Spacing::Padding;
            // The shell has not finished reflowing or has a different template.
            self.candidate = None;
            return;
        }
        self.reason = Spacing::Idle;
        self.changed = None;
        self.last_good = Some(ValidUntil::confirmed(now));
        let next = bar.target(edge, icons, self.applied, c);
        if next == self.requested {
            self.candidate = None;
            self.opening = None;
            return;
        }
        if self.candidate.replace(next) != Some(next) {
            return;
        }
        if next == 0 {
            self.reset();
            return;
        }
        self.changes
            .retain(|&t| now.duration_since(t) < Duration::from_secs(10));
        if self.changes.len() >= 8 {
            self.suspend(now, Spacing::Unstable);
            return;
        }
        if self.lease.is_none() {
            if self.opening.is_none() {
                self.opening = std::thread::Builder::new()
                    .name("space-monitor-layout".into())
                    .spawn(move || Connection::open(bar.hwnd))
                    .ok();
                if self.opening.is_none() {
                    self.suspend(now, Spacing::Unavailable);
                }
                return;
            }
            if !self.opening.as_ref().is_some_and(|j| j.is_finished()) {
                return;
            }
            match self.opening.take().and_then(|j| j.join().ok()) {
                Some(Ok(connection)) => {
                    self.reported = None;
                    self.lease = connection.begin();
                }
                Some(Err(fault)) => {
                    let reason = match fault {
                        Fault::MissingHost => Spacing::MissingHost,
                        Fault::Unsupported => Spacing::Unsupported,
                        Fault::Incompatible => Spacing::Incompatible,
                        Fault::Component => Spacing::Component,
                        Fault::Temporary => Spacing::Unavailable,
                    };
                    self.suspend(now, reason);
                    if self.reported == Some(fault) {
                        return;
                    }
                    self.warning = match fault {
                        Fault::Incompatible => Some(
                            "资源管理器仍在使用旧版布局组件。机况暂用现有空间，下次登录后会重试。",
                        ),
                        Fault::Component => {
                            Some("机况布局组件缺失或校验失败。已使用现有空间，请检查更新包。")
                        }
                        _ => None,
                    };
                    self.reported = Some(fault);
                    return;
                }
                _ => {}
            }
        }
        if self.lease.as_mut().is_some_and(|m| m.set(next)) {
            self.requested = next;
            self.applied = 0;
            self.changed = Some(now);
            self.changes.push_back(now);
            self.candidate = None;
        } else {
            self.suspend(now, Spacing::Unavailable);
        }
    }
    #[cfg(test)]
    pub(super) fn pixels(&self) -> i32 {
        self.applied
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reason_expires_and_a_new_bar_does_not_inherit_it() {
        let t = Instant::now();
        let mut s = Space::default();
        s.maintain(host(144), t, false);
        s.suspend(t, Spacing::NoAck);
        assert_eq!(s.status(t), Spacing::NoAck);
        assert_eq!(s.status(t + Duration::from_secs(31)), Spacing::Idle);
        s.maintain(host(192), t, false);
        assert_eq!(s.status(t), Spacing::Idle);
        s.requested = 64;
        assert_eq!(s.status(t), Spacing::Adjusting);
        s.applied = 64;
        assert_eq!(s.status(t), Spacing::Applied(64));
    }
    fn host(dpi: i32) -> Bar {
        Bar {
            hwnd: 1,
            tray_hwnd: 2,
            left: 1920,
            top: 0,
            width: 72,
            height: 2160,
            start: 624,
            start_end: 693,
            tray: 1500,
            dpi,
        }
    }
    #[test]
    fn relative_tray_padding_and_host_changes() {
        for base in [0, 2, 3, 4, 8, 17] {
            let mut s = Space::default();
            let bar = host(144);
            let now = Instant::now();
            s.maintain(bar, now, false);
            assert!(s.aligned(bar, bar.tray + base));
            s.requested = 48;
            assert!(s.settling());
            s.applied = 48;
            assert!(!s.settling());
            for drift in [-2, 0, 1, 3] {
                assert!(s.aligned(bar, bar.tray + 48 + base + drift));
            }
            assert!(!s.aligned(bar, bar.tray + 48 + base + 4));
            assert_eq!(s.baseline, Some(base));
            s.maintain(host(192), now, false);
            assert_eq!(s.baseline, None);
            assert!(!s.aligned(host(192), bar.tray + 60));
        }
    }
    #[test]
    fn confirmed_rounding_does_not_expire_after_six_seconds() {
        let bar = host(144);
        let t = Instant::now();
        let mut s = Space::default();
        s.maintain(bar, t, false);
        assert!(s.aligned(bar, bar.tray + 3));
        s.requested = 11;
        s.applied = 11;
        s.changed = Some(t);
        let mut c = Settings::default();
        c.auto_space = true;
        let icons = bar.tray + 15;
        let edge =
            icons - bar.height_for(c.order.len(), 1, &c) - 2 * ((c.gap * bar.dpi + 48) / 96) - 1;
        for i in 1..=45 {
            let now = t + Duration::from_secs(i);
            s.observe(bar, &c, edge, icons, now, now);
            assert_eq!(s.last_good, Some(ValidUntil::confirmed(now)));
            assert!(!s.settling());
        }
    }
}
