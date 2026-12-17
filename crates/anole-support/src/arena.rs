use std::marker::PhantomData;
use std::ops::{Index, IndexMut};

pub trait ArenaId: Copy {
    fn from_index(index: usize) -> Self;
    fn index(self) -> usize;
}

#[macro_export]
macro_rules! define_id {
    ($name:ident) => {
        // `u32` is smaller than `usize` on 64-bit platforms. And `NonZeroU32` is smaller than `Option<u32>` because
        // it can use the zero value as a `None`. So this is a compact representation of an ID that can be used so many times.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(::std::num::NonZeroU32);

        impl $crate::arena::ArenaId for $name {
            fn from_index(index: usize) -> Self {
                let raw = index
                    .checked_add(1)
                    .and_then(|value| u32::try_from(value).ok())
                    .expect("arena ID overflow");

                Self(::std::num::NonZeroU32::new(raw).unwrap())
            }

            fn index(self) -> usize {
                self.0.get() as usize - 1
            }
        }
    };
}

/// Arena-backed storage addressed by stable, typed IDs.
///
/// Each allocation appends a new slot and returns an ID that remains bound to
/// that slot for the lifetime of the arena. Removing a value leaves a tombstone,
/// and removed IDs are never reused.
#[derive(Debug)]
pub struct Arena<I, T> {
    /// Removed slots remain as tombstones. IDs are never reused.
    items: Vec<Option<T>>,
    /// Live item count, excluding tombstones.
    len: usize,
    _marker: PhantomData<I>,
}

impl<I, T> Arena<I, T>
where
    I: ArenaId,
{
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            items: Vec::with_capacity(capacity),
            len: 0,
            _marker: PhantomData,
        }
    }

    pub fn alloc(&mut self, value: T) -> I {
        let id = I::from_index(self.items.len());
        self.items.push(Some(value));
        self.len += 1;
        id
    }

    pub fn get(&self, id: I) -> Option<&T> {
        self.items.get(id.index()).and_then(Option::as_ref)
    }

    pub fn get_mut(&mut self, id: I) -> Option<&mut T> {
        self.items.get_mut(id.index()).and_then(Option::as_mut)
    }

    /// Removes the value associated with the given ID from the arena, returning it if it was present.
    /// The ID is not reused, and the slot remains as a tombstone.
    pub fn remove(&mut self, id: I) -> Option<T> {
        let value = self.items.get_mut(id.index())?.take()?;
        self.len -= 1;
        Some(value)
    }

    pub fn contains(&self, id: I) -> bool {
        self.get(id).is_some()
    }

    /// Returns the number of allocated items in the arena, excluding tombstones.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Returns the number of slots in the arena, including tombstones.
    pub fn slots_len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn iter(&self) -> impl Iterator<Item = (I, &T)> {
        self.items
            .iter()
            .enumerate()
            .filter_map(|(index, item)| item.as_ref().map(|value| (I::from_index(index), value)))
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (I, &mut T)> {
        self.items
            .iter_mut()
            .enumerate()
            .filter_map(|(index, item)| item.as_mut().map(|value| (I::from_index(index), value)))
    }

    pub fn ids(&self) -> impl Iterator<Item = I> {
        self.iter().map(|(id, _)| id)
    }

    pub fn values(&self) -> impl Iterator<Item = &T> {
        self.items.iter().filter_map(Option::as_ref)
    }

    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.items.iter_mut().filter_map(Option::as_mut)
    }
}

impl<I, T> Default for Arena<I, T>
where
    I: ArenaId,
{
    fn default() -> Self {
        Self {
            items: Vec::new(),
            len: 0,
            _marker: PhantomData,
        }
    }
}

impl<I, T> Index<I> for Arena<I, T>
where
    I: ArenaId,
{
    type Output = T;

    fn index(&self, id: I) -> &Self::Output {
        self.get(id).expect("invalid arena ID")
    }
}

impl<I, T> IndexMut<I> for Arena<I, T>
where
    I: ArenaId,
{
    fn index_mut(&mut self, id: I) -> &mut Self::Output {
        self.get_mut(id).expect("invalid arena ID")
    }
}

/// Auxiliary data indexed by IDs from an arena.
///
/// Unlike `Arena`, a `SideTable` does not own the entities identified by `I`.
/// It stores optional information associated with those entities.
#[derive(Debug)]
pub struct SideTable<I, T> {
    values: Vec<Option<T>>,
    _marker: PhantomData<I>,
}

impl<I, T> SideTable<I, T>
where
    I: ArenaId,
{
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            values: Vec::with_capacity(capacity),
            _marker: PhantomData,
        }
    }

    pub fn get(&self, id: I) -> Option<&T> {
        self.values.get(id.index()).and_then(Option::as_ref)
    }

    pub fn get_mut(&mut self, id: I) -> Option<&mut T> {
        self.values.get_mut(id.index()).and_then(Option::as_mut)
    }

    pub fn contains(&self, id: I) -> bool {
        self.get(id).is_some()
    }

    /// Inserts a value associated with the given ID into the side table, returning the previous value if it was present.
    /// It assumes that the ID is valid and has been allocated in the corresponding arena.
    pub fn insert(&mut self, id: I, value: T) -> Option<T> {
        let index = id.index();

        if index >= self.values.len() {
            self.values.resize_with(index + 1, || None);
        }

        self.values[index].replace(value)
    }

    /// Removes the value associated with the given ID from the arena, returning it if it was present.
    /// The ID is not reused, and the slot remains as a tombstone.
    pub fn remove(&mut self, id: I) -> Option<T> {
        self.values.get_mut(id.index()).and_then(Option::take)
    }
}

impl<I, T> Default for SideTable<I, T>
where
    I: ArenaId,
{
    fn default() -> Self {
        Self {
            values: Vec::new(),
            _marker: PhantomData,
        }
    }
}

impl<I, T> Index<I> for SideTable<I, T>
where
    I: ArenaId,
{
    type Output = T;

    fn index(&self, id: I) -> &Self::Output {
        self.get(id).expect("missing side-table entry")
    }
}

impl<I, T> IndexMut<I> for SideTable<I, T>
where
    I: ArenaId,
{
    fn index_mut(&mut self, id: I) -> &mut Self::Output {
        self.get_mut(id).expect("missing side-table entry")
    }
}
