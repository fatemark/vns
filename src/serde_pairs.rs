//! `#[serde(with = "crate::serde_pairs")]` for maps whose keys are not strings (tuples, numbers).
//!
//! JSON objects only allow string keys, so these maps are written as a list of `[key, value]`
//! pairs instead. Bincode encodes a map and a sequence of pairs with the same bytes (a length
//! followed by key/value data), so the attribute is also safe on types that must keep reading
//! old bincode save files.

use serde::de::{Deserialize, Deserializer};
use serde::ser::{Serialize, Serializer};
use std::collections::HashMap;
use std::hash::Hash;

pub fn serialize<K, V, S>(map: &HashMap<K, V>, serializer: S) -> Result<S::Ok, S::Error>
where
    K: Serialize,
    V: Serialize,
    S: Serializer,
{
    serializer.collect_seq(map.iter())
}

pub fn deserialize<'de, K, V, D>(deserializer: D) -> Result<HashMap<K, V>, D::Error>
where
    K: Deserialize<'de> + Eq + Hash,
    V: Deserialize<'de>,
    D: Deserializer<'de>,
{
    let pairs = Vec::<(K, V)>::deserialize(deserializer)?;
    Ok(pairs.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use serde::{Deserialize, Serialize};
    use std::collections::HashMap;

    #[derive(Serialize, Deserialize, PartialEq, Debug)]
    struct Plain {
        map: HashMap<(i32, i32), String>,
    }

    #[derive(Serialize, Deserialize, PartialEq, Debug)]
    struct Paired {
        #[serde(with = "super")]
        map: HashMap<(i32, i32), String>,
    }

    #[test]
    fn bincode_bytes_match_a_plain_map() {
        let map: HashMap<(i32, i32), String> = [((1, 2), "a".to_string())].into_iter().collect();
        let plain = bincode::serialize(&Plain { map: map.clone() }).unwrap();
        let paired = bincode::serialize(&Paired { map: map.clone() }).unwrap();
        assert_eq!(plain, paired);
        let decoded: Paired = bincode::deserialize(&plain).unwrap();
        assert_eq!(decoded.map, map);
    }

    #[test]
    fn json_round_trips_tuple_keys() {
        let map: HashMap<(i32, i32), String> = [((3, 4), "b".to_string())].into_iter().collect();
        let json = serde_json::to_string(&Paired { map: map.clone() }).unwrap();
        let decoded: Paired = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded.map, map);
    }
}
