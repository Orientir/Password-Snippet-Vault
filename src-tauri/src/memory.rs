//! Затирает каждый освобождаемый блок памяти. Мастер-пароль приходит из окна строкой JSON,
//! и её промежуточные копии в чужих библиотеках иначе оставались бы в куче.

use std::alloc::{GlobalAlloc, Layout, System};

use zeroize::Zeroize;

pub struct WipingAllocator;

// `realloc` не переопределён: стандартный выделяет новый блок и освобождает старый через `dealloc`.
unsafe impl GlobalAlloc for WipingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        System.alloc(layout)
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        System.alloc_zeroed(layout)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        std::slice::from_raw_parts_mut(ptr.cast::<std::mem::MaybeUninit<u8>>(), layout.size()).zeroize();
        System.dealloc(ptr, layout);
    }
}
