//! Sparse slot -> dense row; generation protected, no unsafe.
use crate::entity::{Handle, WorldError};
#[derive(Debug)]
pub(crate) struct Column<T> {
    sparse: Vec<Option<usize>>,
    handles: Vec<Handle>,
    values: Vec<T>,
}
impl<T> Column<T> {
    pub(crate) fn new() -> Self {
        Self {
            sparse: vec![],
            handles: vec![],
            values: vec![],
        }
    }
    fn row(&self, h: Handle) -> Option<usize> {
        let i = self.sparse.get(h.slot as usize).copied().flatten()?;
        if self.handles.get(i) == Some(&h) {
            Some(i)
        } else {
            None
        }
    }
    pub(crate) fn len(&self) -> usize {
        self.values.len()
    }
    pub(crate) fn get(&self, h: Handle) -> Option<&T> {
        self.row(h).and_then(|i| self.values.get(i))
    }
    pub(crate) fn insert_new(&mut self, h: Handle, v: T) {
        let s = h.slot as usize;
        if s >= self.sparse.len() {
            self.sparse.resize(s + 1, None)
        }
        assert!(self.sparse[s].is_none());
        self.sparse[s] = Some(self.values.len());
        self.handles.push(h);
        self.values.push(v);
    }
    pub(crate) fn replace(&mut self, h: Handle, v: T) -> Option<T> {
        let i = self.row(h)?;
        Some(std::mem::replace(&mut self.values[i], v))
    }
    pub(crate) fn remove(&mut self, h: Handle) -> Option<T> {
        let i = self.row(h)?;
        self.sparse[h.slot as usize] = None;
        self.handles.swap_remove(i);
        let v = self.values.swap_remove(i);
        if let Some(moved) = self.handles.get(i) {
            self.sparse[moved.slot as usize] = Some(i)
        }
        Some(v)
    }
    pub(crate) fn iter(&self) -> impl Iterator<Item = (Handle, &T)> {
        self.handles.iter().copied().zip(self.values.iter())
    }
    pub(crate) fn validate(&self) -> Result<(), WorldError> {
        if self.values.len() != self.handles.len() {
            return Err(WorldError::Invariant);
        }
        for (i, &h) in self.handles.iter().enumerate() {
            if self.row(h) != Some(i) {
                return Err(WorldError::Invariant);
            }
        }
        for (slot, cell) in self.sparse.iter().enumerate() {
            if let Some(i) = *cell {
                if self.handles.get(i).map(|h| h.slot as usize) != Some(slot) {
                    return Err(WorldError::Invariant);
                }
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::WorldKey;
    fn h(slot: u32, generation: u32) -> Handle {
        Handle {
            world: WorldKey::new(1),
            instance: 1,
            slot,
            generation,
        }
    }
    #[test]
    fn swap_remove_updates_backlink() {
        let mut c = Column::new();
        c.insert_new(h(0, 0), 10);
        c.insert_new(h(1, 0), 20);
        c.insert_new(h(2, 0), 30);
        assert_eq!(c.remove(h(1, 0)), Some(20));
        assert_eq!(c.get(h(2, 0)), Some(&30));
        c.insert_new(h(1, 1), 40);
        assert_eq!(c.get(h(1, 0)), None);
        assert_eq!(c.replace(h(1, 1), 41), Some(40));
        c.validate().unwrap();
    }
}
