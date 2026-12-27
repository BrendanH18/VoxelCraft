//! The seven functions the game gives a mod, made safe. Everything else in
//! the crate goes through here. Off WebAssembly the fake game of
//! [`testing`](crate::testing) answers instead.

#[cfg(target_arch = "wasm32")]
mod game {
    #[link(wasm_import_module = "voxelcraft")]
    unsafe extern "C" {
        pub fn call(ptr: *const u8, len: usize) -> usize;
        pub fn read(ptr: *mut u8, cap: usize) -> usize;
        pub fn answer(ptr: *const u8, len: usize);
        pub fn log(level: i32, ptr: *const u8, len: usize);
        pub fn block_get(level: i32, x: i32, y: i32, z: i32) -> i32;
        pub fn block_set(level: i32, x: i32, y: i32, z: i32, state: i32) -> i32;
        pub fn random() -> i64;
    }
}

#[cfg(target_arch = "wasm32")]
mod safe {
    use super::game;

    /// Runs an operation and returns its reply.
    pub fn call(request: &[u8]) -> Vec<u8> {
        // SAFETY: the game reads `len` bytes at `ptr`, which is the slice.
        let len = unsafe { game::call(request.as_ptr(), request.len()) };
        pending(len)
    }

    /// The `len` bytes the game has ready: an event or a reply.
    pub fn pending(len: usize) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(len);
        // SAFETY: the game writes at most `cap` bytes at `ptr` and returns
        // how many it wrote, and the vector has room for `cap`.
        unsafe {
            let read = game::read(bytes.as_mut_ptr(), bytes.capacity());
            bytes.set_len(read);
        }
        bytes
    }

    pub fn answer(answer: &[u8]) {
        // SAFETY: the game reads `len` bytes at `ptr`, which is the slice.
        unsafe { game::answer(answer.as_ptr(), answer.len()) }
    }

    pub fn log(level: i32, line: &str) {
        // SAFETY: as in `answer`.
        unsafe { game::log(level, line.as_ptr(), line.len()) }
    }

    pub fn block_get(level: i32, [x, y, z]: [i32; 3]) -> i32 {
        // SAFETY: it takes any numbers and touches no memory.
        unsafe { game::block_get(level, x, y, z) }
    }

    pub fn block_set(level: i32, [x, y, z]: [i32; 3], state: i32) -> i32 {
        // SAFETY: as in `block_get`.
        unsafe { game::block_set(level, x, y, z, state) }
    }

    /// What `block_get` and `block_set` call the level `id`.
    pub fn level_number(id: &str) -> Option<i32> {
        crate::call_as("world.level_number", serde_json::json!({"level": id})).ok()
    }

    pub fn random() -> u64 {
        // SAFETY: as in `block_get`.
        unsafe { game::random() as u64 }
    }
}

#[cfg(not(target_arch = "wasm32"))]
use crate::testing::raw as safe;

pub(crate) use safe::{answer, block_get, block_set, call, level_number, log, pending, random};
