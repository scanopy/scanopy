//! A list stored in `organizations.notifications` that keeps the entries this build can't read.

use std::hash::{Hash, Hasher};
use std::ops::{Deref, DerefMut};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::DeserializeOwned};

/// A stored list whose entries a newer build can add variants to. Reading it keeps each entry this
/// build can't parse as written, and writing it stores them back after the ones it can.
///
/// Without this, one entry from a newer build fails the whole `notifications` read, which falls
/// back to empty bookkeeping. The org's next write then saves it empty, and the next sweep reports
/// every open Setup step and Issue as Opened again. During a deploy, the old container reads what
/// the new one's boot sweep wrote, so each new Issue type or priority would cause that.
///
/// The code reads and edits only the entries it can parse, through `Deref<Target = Vec<T>>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredList<T> {
    known: Vec<T>,
    unread: Vec<serde_json::Value>,
}

impl<T> Default for StoredList<T> {
    fn default() -> Self {
        Self {
            known: Vec::new(),
            unread: Vec::new(),
        }
    }
}

impl<T: DeserializeOwned> StoredList<T> {
    /// The list `values` stores: each one this build parses, and the rest kept as written.
    pub fn from_values(values: Vec<serde_json::Value>) -> Self {
        let mut list = Self::default();
        for value in values {
            match serde_json::from_value::<T>(value.clone()) {
                Ok(entry) => list.known.push(entry),
                Err(_) => list.unread.push(value),
            }
        }
        list
    }
}

/// Serializes only the entries this build parsed, for a list an API response carries: a client
/// can't read the rest either. Storage writes the whole list through `Serialize`.
pub fn serialize_known<T: Serialize, S: Serializer>(
    list: &StoredList<T>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    list.known.serialize(serializer)
}

impl<T> From<Vec<T>> for StoredList<T> {
    fn from(known: Vec<T>) -> Self {
        Self {
            known,
            unread: Vec::new(),
        }
    }
}

impl<T> Deref for StoredList<T> {
    type Target = Vec<T>;
    fn deref(&self) -> &Vec<T> {
        &self.known
    }
}

impl<T> DerefMut for StoredList<T> {
    fn deref_mut(&mut self) -> &mut Vec<T> {
        &mut self.known
    }
}

impl<'a, T> IntoIterator for &'a StoredList<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.known.iter()
    }
}

impl<'a, T> IntoIterator for &'a mut StoredList<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.known.iter_mut()
    }
}

impl<T: Hash> Hash for StoredList<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.known.hash(state);
        for value in &self.unread {
            value.to_string().hash(state);
        }
    }
}

impl<T: Serialize> Serialize for StoredList<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq;
        let mut seq = serializer.serialize_seq(Some(self.known.len() + self.unread.len()))?;
        for entry in &self.known {
            seq.serialize_element(entry)?;
        }
        for value in &self.unread {
            seq.serialize_element(value)?;
        }
        seq.end()
    }
}

impl<'de, T: DeserializeOwned> Deserialize<'de> for StoredList<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_values(Vec::<serde_json::Value>::deserialize(
            deserializer,
        )?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    enum Step {
        Known,
    }

    /// An entry this build can't parse survives a read, an edit and a write.
    #[test]
    fn an_unread_entry_is_written_back_after_an_edit() {
        let stored = json!(["Known", "FromANewerBuild"]);
        let mut list: StoredList<Step> = serde_json::from_value(stored).unwrap();
        assert_eq!(*list, vec![Step::Known]);

        list.clear();
        assert_eq!(
            serde_json::to_value(&list).unwrap(),
            json!(["FromANewerBuild"])
        );
    }
}
