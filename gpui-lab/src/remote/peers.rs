//! Both pairing records live in one Android Keystore-sealed AtomicFile. Only
//! public peer ids are returned to the UI. A failed dial never commits a key.
use super::{Failure, Identity, Result, Zeroizing};
pub use proteus_phone::EndpointId;

// v1 (no magic) has a 64-byte *ASCII hex* public id at offset 32. Use a
// discriminant outside its alphabet, not a magic prefix on random key bytes.
const VERSION: u8 = 2;
const SLOTS: usize = 2;
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub struct Hosts {
    pub ids: [Option<EndpointId>; SLOTS],
    pub current: usize,
}
impl Hosts {
    pub fn active(self) -> Option<EndpointId> {
        self.ids[self.current]
    }
    pub fn can_add(self) -> bool {
        self.ids.contains(&None)
    }
    pub fn label(self, index: usize) -> String {
        self.ids[index].map_or_else(
            || "Компьютер".to_owned(),
            |id| format!("ПК {} · {}", index + 1, &id.to_string()[..6]),
        )
    }
}
#[derive(Default)]
pub struct Store {
    slots: [Option<Identity>; SLOTS],
    active: usize,
}
impl Store {
    pub fn hosts(&self) -> Hosts {
        Hosts {
            ids: self.slots.each_ref().map(|s| s.as_ref().map(|r| r.peer)),
            current: self.active,
        }
    }
    pub fn decode(src: &[u8]) -> Result<Self> {
        let mut store = Self::default();
        if src.is_empty() {
            return Ok(store);
        }
        if src.get(32) != Some(&VERSION) {
            store.slots[0] = Some(Identity::decode(src)?);
            return Ok(store);
        }
        if src[..32] != [0; 32] {
            return Err(Failure::Storage);
        }
        store.active = *src.get(33).ok_or(Failure::Storage)? as usize;
        let mut tail = &src[34..];
        for slot in &mut store.slots {
            let [high, low, rest @ ..] = tail else {
                return Err(Failure::Storage);
            };
            let len = u16::from_be_bytes([*high, *low]) as usize;
            let (data, rest) = rest.split_at_checked(len).ok_or(Failure::Storage)?;
            if len > 0 {
                *slot = Some(Identity::decode(data)?);
            }
            tail = rest;
        }
        if !tail.is_empty()
            || store.slots.get(store.active).is_none_or(Option::is_none)
            || store.hosts().ids[0] == store.hosts().ids[1]
        {
            return Err(Failure::Storage);
        }
        Ok(store)
    }
    pub fn encode(&self) -> Zeroizing<Vec<u8>> {
        // Allocate once to avoid leaving a copy behind after reallocation.
        let mut data = Zeroizing::new(Vec::with_capacity(38 + 2 * (96 + super::MAX_LINK)));
        if self.slots[self.active].is_none() {
            return data;
        }
        data.resize(32, 0);
        data.extend([VERSION, self.active as u8]);
        for slot in &self.slots {
            if let Some(id) = slot {
                let bytes = id.encode();
                data.extend((bytes.len() as u16).to_be_bytes());
                data.extend_from_slice(&bytes);
            } else {
                data.extend([0, 0]);
            }
        }
        data
    }
    pub fn add(&mut self, id: Identity) -> Result<()> {
        if self.hosts().ids.contains(&Some(id.peer)) {
            return Err(Failure::Pairing);
        }
        let i = self
            .slots
            .iter()
            .position(Option::is_none)
            .ok_or(Failure::Busy)?;
        self.slots[i] = Some(id);
        self.active = i;
        Ok(())
    }
    pub fn select(&mut self, peer: EndpointId) -> Result<()> {
        self.active = self
            .hosts()
            .ids
            .iter()
            .position(|&p| p == Some(peer))
            .ok_or(Failure::Stale)?;
        Ok(())
    }
    pub fn remove(&mut self, peer: EndpointId) -> Result<()> {
        if self.hosts().active() != Some(peer) {
            return Err(Failure::Stale);
        }
        self.slots[self.active] = None;
        self.active = self
            .slots
            .iter()
            .position(Option::is_some)
            .unwrap_or_default();
        Ok(())
    }
    pub fn take(mut self) -> Option<Identity> {
        self.slots[self.active].take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::{SecretKey, Ticket};
    fn id(n: u8) -> Identity {
        let peer = SecretKey::from_bytes(&[n; 32]).public();
        Ticket::parse(&format!(
            "proteus://pair?v=1&peer={peer}&code={}",
            "ab".repeat(32)
        ))
        .unwrap()
        .identity
    }
    #[test]
    fn old_pair_is_preserved_across_add_and_relaunch_and_individual_forget() {
        let first = id(1);
        let old = first.encode();
        let (a, b) = (first.peer, id(2).peer);
        let mut s = Store::decode(&old).unwrap();
        assert_eq!(s.hosts().active(), Some(a));
        s.add(id(2)).unwrap();
        let data = s.encode();
        assert!(!data.windows(64).any(|x| x == "ab".repeat(32).as_bytes()));
        let mut s = Store::decode(&data).unwrap();
        assert_eq!(s.hosts().active(), Some(b));
        assert!(s.remove(a).is_err());
        assert!(s.add(id(3)).is_err());
        assert!(s.add(id(1)).is_err());
        assert!(s.select(id(4).peer).is_err());
        assert!(s.encode().as_slice() == data.as_slice());
        s.select(a).unwrap();
        let after = s.encode();
        assert!(
            Store::decode(&after)
                .unwrap()
                .take()
                .unwrap()
                .encode()
                .as_slice()
                == old.as_slice()
        );
        s.remove(a).unwrap();
        let mut s = Store::decode(&s.encode()).unwrap();
        assert!(s.hosts().can_add());
        assert_eq!(s.hosts().active(), Some(b));
        assert_eq!(s.hosts().current, 1);
        s.remove(b).unwrap();
        assert!(s.encode().is_empty());
    }
    #[test]
    fn malformed_stores_are_not_silently_replaced() {
        let mut s = Store::default();
        s.add(id(1)).unwrap();
        s.add(id(2)).unwrap();
        let mut bytes = s.encode();
        for n in 1..bytes.len() {
            assert!(Store::decode(&bytes[..n]).is_err());
        }
        bytes[33] = 2;
        assert!(Store::decode(&bytes).is_err());
        bytes[33] = 1;
        bytes.push(0);
        assert!(Store::decode(&bytes).is_err());
    }
}
