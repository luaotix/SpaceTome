//! Reject duplicate object keys, including escaped spellings, at every level.
use anyhow::{ensure, Result};
use serde::de::{self, DeserializeSeed, Deserializer, Visitor};
use serde_json::Value;
struct Json(usize);
impl<'de> DeserializeSeed<'de> for Json {
    type Value = Value;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> std::result::Result<Value, D::Error> {
        d.deserialize_any(self)
    }
}
impl<'de> Visitor<'de> for Json {
    type Value = Value;
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("JSON")
    }
    fn visit_map<M: de::MapAccess<'de>>(
        self,
        mut input: M,
    ) -> std::result::Result<Value, M::Error> {
        let next = self
            .0
            .checked_sub(1)
            .ok_or_else(|| de::Error::custom("嵌套过深"))?;
        let mut obj = serde_json::Map::new();
        while let Some(k) = input.next_key::<String>()? {
            if obj.contains_key(&k) {
                return Err(de::Error::custom("重复属性"));
            }
            obj.insert(k, input.next_value_seed(Json(next))?);
        }
        Ok(Value::Object(obj))
    }
    fn visit_seq<S: de::SeqAccess<'de>>(
        self,
        mut input: S,
    ) -> std::result::Result<Value, S::Error> {
        let next = self
            .0
            .checked_sub(1)
            .ok_or_else(|| de::Error::custom("嵌套过深"))?;
        let mut arr = vec![];
        while let Some(v) = input.next_element_seed(Json(next))? {
            arr.push(v);
        }
        Ok(Value::Array(arr))
    }
    fn visit_bool<E>(self, v: bool) -> std::result::Result<Value, E> {
        Ok(Value::Bool(v))
    }
    fn visit_str<E>(self, v: &str) -> std::result::Result<Value, E> {
        Ok(Value::String(v.to_owned()))
    }
    fn visit_i64<E>(self, v: i64) -> std::result::Result<Value, E> {
        Ok(Value::from(v))
    }
    fn visit_u64<E>(self, v: u64) -> std::result::Result<Value, E> {
        Ok(Value::from(v))
    }
    fn visit_f64<E>(self, v: f64) -> std::result::Result<Value, E> {
        Ok(Value::from(v))
    }
    fn visit_unit<E>(self) -> std::result::Result<Value, E> {
        Ok(Value::Null)
    }
}
pub fn parse(raw: &[u8], depth: usize) -> Result<Value> {
    let mut de =
        serde_json::Deserializer::from_slice(raw.strip_prefix(&[239, 187, 191]).unwrap_or(raw));
    let value = Json(depth).deserialize(&mut de)?;
    de.end()?;
    Ok(value)
}
pub fn fields(v: &Value, allowed: &[&str]) -> Result<()> {
    ensure!(
        v.as_object()
            .is_some_and(|m| m.keys().all(|k| allowed.contains(&k.as_str()))),
        "无效属性"
    );
    Ok(())
}
