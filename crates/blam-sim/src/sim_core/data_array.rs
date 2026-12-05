//! Generic clean-room implementation of Blam's `'d@t@'` datum slab allocator
//! (`docs/engine_world_sync.md`), with deterministic initial handle generation
//! seeding (`data_array_generation_seed`), O(1) generation-checked handles,
//! bitset tracking, and `DataArrayHeader` snapshot export.

use crate::world::{data_array_generation_seed, DataArrayHeader, DATA_ARRAY_MAGIC};

/// 32-bit Blam datum handle packing `(generation << 16) | slot_index`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct DatumHandle(pub u32);

impl DatumHandle {
    /// Sentinel invalid handle (`-1` / `0xFFFF_FFFF`).
    pub const NONE: Self = Self(0xffff_ffff);

    /// Constructs a handle from a non-zero 16-bit generation and 16-bit slot index.
    pub const fn new(generation: u16, index: u16) -> Self {
        Self(((generation as u32) << 16) | (index as u32))
    }

    pub const fn is_none(self) -> bool {
        self.0 == Self::NONE.0
    }

    pub const fn index(self) -> u16 {
        (self.0 & 0xffff) as u16
    }

    pub const fn generation(self) -> u16 {
        (self.0 >> 16) as u16
    }
}

#[derive(Debug)]
struct Slot<T> {
    generation: u16,
    value: Option<T>,
}

/// Clean-room Blam `'d@t@'` data array holding up to `capacity` elements of `T`.
#[derive(Debug)]
pub struct DataArray<T> {
    name: [u8; 32],
    capacity: usize,
    first_unallocated: usize,
    actual_count: usize,
    next_identifier: u16,
    valid: bool,
    slots: Vec<Slot<T>>,
}

impl<T> DataArray<T> {
    /// Creates a new `DataArray<T>` seeded identically to CU4 Blam's `'d@t@'`
    /// constructors (`data_array_generation_seed(name)`).
    pub fn new(name: &str, capacity: usize) -> Self {
        assert!(capacity <= u16::MAX as usize, "Blam data_array capacity fits in u16");
        let mut name_buf = [0u8; 32];
        let bytes = name.as_bytes();
        let copy_len = bytes.len().min(31);
        name_buf[..copy_len].copy_from_slice(&bytes[..copy_len]);

        let seed = data_array_generation_seed(bytes).unwrap_or(0x8001);
        let mut slots = Vec::with_capacity(capacity);
        for _ in 0..capacity {
            slots.push(Slot {
                generation: 0,
                value: None,
            });
        }

        Self {
            name: name_buf,
            capacity,
            first_unallocated: 0,
            actual_count: 0,
            next_identifier: seed,
            valid: true,
            slots,
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn len(&self) -> usize {
        self.actual_count
    }

    pub fn is_empty(&self) -> bool {
        self.actual_count == 0
    }

    pub fn first_unallocated(&self) -> usize {
        self.first_unallocated
    }

    pub fn next_identifier(&self) -> u16 {
        self.next_identifier
    }

    /// Exports an exact CU4 `0x70`-byte [`DataArrayHeader`] snapshot of this table's metadata.
    pub fn header_snapshot(&self, element_size: usize) -> DataArrayHeader {
        let data_offset = 0x70u64;
        let bitset_offset = data_offset + (self.capacity as u64) * (element_size as u64);
        DataArrayHeader {
            name: self.name,
            element_size: element_size as u64,
            magic: DATA_ARRAY_MAGIC,
            maximum_count: self.capacity as u32,
            alignment_bits: 0,
            valid: u8::from(self.valid),
            flags: 0x0004,
            _pad34: 0,
            allocator: 0,
            _reserved40: 0,
            first_unallocated: self.first_unallocated as u32,
            actual_count: self.actual_count as u32,
            next_identifier: self.next_identifier,
            _pad4e: 0,
            data_ptr: 0,
            bitset_ptr: 0,
            data_offset,
            bitset_offset,
        }
    }

    /// Allocates the lowest free slot, stamping a non-zero `u16` generation.
    pub fn allocate(&mut self, value: T) -> Option<DatumHandle> {
        let idx = self.slots.iter().position(|s| s.value.is_none())?;
        let gen = self.next_identifier;
        self.next_identifier = self.next_identifier.wrapping_add(1);
        if self.next_identifier == 0 {
            self.next_identifier = 1;
        }
        self.slots[idx].generation = gen;
        self.slots[idx].value = Some(value);
        self.actual_count += 1;
        if idx + 1 > self.first_unallocated {
            self.first_unallocated = idx + 1;
        }
        Some(DatumHandle::new(gen, idx as u16))
    }

    /// Resolves `handle` if its slot is live and its 16-bit generation matches (`0x405e38`).
    pub fn get(&self, handle: DatumHandle) -> Option<&T> {
        if handle.is_none() || handle.generation() == 0 {
            return None;
        }
        let idx = handle.index() as usize;
        let slot = self.slots.get(idx)?;
        if slot.generation != 0 && slot.generation == handle.generation() {
            slot.value.as_ref()
        } else {
            None
        }
    }

    /// Mutably resolves `handle` if its slot is live and its 16-bit generation matches.
    pub fn get_mut(&mut self, handle: DatumHandle) -> Option<&mut T> {
        if handle.is_none() || handle.generation() == 0 {
            return None;
        }
        let idx = handle.index() as usize;
        let slot = self.slots.get_mut(idx)?;
        if slot.generation != 0 && slot.generation == handle.generation() {
            slot.value.as_mut()
        } else {
            None
        }
    }

    /// Frees `handle`, zeroing the slot's generation so stale handles are rejected.
    pub fn free(&mut self, handle: DatumHandle) -> Option<T> {
        if handle.is_none() || handle.generation() == 0 {
            return None;
        }
        let idx = handle.index() as usize;
        let slot = self.slots.get_mut(idx)?;
        if slot.generation != 0 && slot.generation == handle.generation() {
            slot.generation = 0;
            self.actual_count -= 1;
            let removed = slot.value.take();
            while self.first_unallocated > 0
                && self.slots[self.first_unallocated - 1].value.is_none()
            {
                self.first_unallocated -= 1;
            }
            removed
        } else {
            None
        }
    }

    /// Iterates over all live `(DatumHandle, &T)` pairs up to `first_unallocated`.
    pub fn iter(&self) -> impl Iterator<Item = (DatumHandle, &T)> {
        self.slots[..self.first_unallocated]
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                s.value
                    .as_ref()
                    .map(|v| (DatumHandle::new(s.generation, i as u16), v))
            })
    }

    /// Iterates mutably over all live `(DatumHandle, &mut T)` pairs up to `first_unallocated`.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (DatumHandle, &mut T)> {
        let limit = self.first_unallocated;
        self.slots[..limit]
            .iter_mut()
            .enumerate()
            .filter_map(|(i, s)| {
                let gen = s.generation;
                s.value
                    .as_mut()
                    .map(|v| (DatumHandle::new(gen, i as u16), v))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_array_matches_cu4_seeds_and_rejects_stale_handles() {
        let mut arr: DataArray<u32> = DataArray::new("object", 8);
        assert_eq!(arr.next_identifier(), 0xe26f);

        let h0 = arr.allocate(100).unwrap();
        assert_eq!(h0.index(), 0);
        assert_eq!(h0.generation(), 0xe26f);
        assert_eq!(arr.get(h0), Some(&100));

        let hdr = arr.header_snapshot(0x18);
        assert!(hdr.is_well_formed());
        assert_eq!(hdr.actual_count, 1);
        assert_eq!(hdr.first_unallocated, 1);

        // Free and reallocate same index -> new generation invalidates h0!
        assert_eq!(arr.free(h0), Some(100));
        assert_eq!(arr.get(h0), None);
        let h1 = arr.allocate(200).unwrap();
        assert_eq!(h1.index(), 0);
        assert_eq!(h1.generation(), 0xe270);
        assert_eq!(arr.get(h0), None);
        assert_eq!(arr.get(h1), Some(&200));
    }

    #[test]
    fn generation_wrap_skips_zero() {
        let mut arr: DataArray<u8> = DataArray::new("test", 4);
        arr.next_identifier = u16::MAX;
        let h_max = arr.allocate(1).unwrap();
        assert_eq!(h_max.generation(), u16::MAX);
        assert_eq!(arr.next_identifier(), 1);
        let h_next = arr.allocate(2).unwrap();
        assert_eq!(h_next.generation(), 1);
    }
}
