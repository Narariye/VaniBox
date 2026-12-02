//! Lock-free Single-Producer Single-Consumer (SPSC) ring buffer.
//!
//! Bounded, preallocated, tanpa mutex atau alokasi heap di audio callback
//! (blueprint §5: "Aturan real-time audio").

use std::{
    cell::UnsafeCell,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};

struct Inner {
    buf: UnsafeCell<Vec<f32>>,
    /// Kapasitas efektif (slot yang bisa dipakai = buf.len() - 1).
    capacity: usize,
    head: AtomicUsize, // indeks baca (dimiliki consumer)
    tail: AtomicUsize, // indeks tulis (dimiliki producer)
}

// Aman untuk dikirim ke dua thread berbeda selama hanya ada 1 producer dan 1 consumer.
unsafe impl Send for Inner {}
unsafe impl Sync for Inner {}

/// Sisi penulis (misal input mic callback).
pub struct SpscProducer {
    inner: Arc<Inner>,
}

/// Sisi pembaca (misal output/monitor/ASRC callback).
pub struct SpscConsumer {
    inner: Arc<Inner>,
}

/// Buat SPSC ring buffer dengan kapasitas `capacity` sample `f32`.
pub fn create_spsc(capacity: usize) -> (SpscProducer, SpscConsumer) {
    assert!(capacity > 0, "kapasitas ring buffer harus > 0");
    let inner = Arc::new(Inner {
        buf: UnsafeCell::new(vec![0.0; capacity + 1]),
        capacity,
        head: AtomicUsize::new(0),
        tail: AtomicUsize::new(0),
    });
    (
        SpscProducer {
            inner: Arc::clone(&inner),
        },
        SpscConsumer { inner },
    )
}

impl SpscProducer {
    /// Jumlah sample yang masih muat ditulis.
    pub fn available_write(&self) -> usize {
        let head = self.inner.head.load(Ordering::Acquire);
        let tail = self.inner.tail.load(Ordering::Relaxed);
        let len = (tail + self.inner.capacity + 1 - head) % (self.inner.capacity + 1);
        self.inner.capacity - len
    }

    /// Rasio isi buffer saat ini (`0.0` = kosong, `1.0` = penuh).
    pub fn fill_ratio(&self) -> f32 {
        let head = self.inner.head.load(Ordering::Acquire);
        let tail = self.inner.tail.load(Ordering::Relaxed);
        let len = (tail + self.inner.capacity + 1 - head) % (self.inner.capacity + 1);
        len as f32 / self.inner.capacity as f32
    }

    /// Tulis sebanyak mungkin sample dari `data` tanpa blocking.
    /// Mengembalikan jumlah sample yang berhasil ditulis (sisanya ter-drop bila penuh).
    pub fn push_slice(&mut self, data: &[f32]) -> usize {
        let cap_plus_one = self.inner.capacity + 1;
        let head = self.inner.head.load(Ordering::Acquire);
        let mut tail = self.inner.tail.load(Ordering::Relaxed);

        let used = (tail + cap_plus_one - head) % cap_plus_one;
        let free = self.inner.capacity - used;
        let to_write = data.len().min(free);
        if to_write == 0 {
            return 0;
        }

        // SAFETY: hanya `SpscProducer` yang menulis ke rentang `[tail .. tail + to_write)`.
        let buf = unsafe { &mut *self.inner.buf.get() };
        let first = to_write.min(cap_plus_one - tail);
        buf[tail..tail + first].copy_from_slice(&data[..first]);
        if to_write > first {
            let second = to_write - first;
            buf[0..second].copy_from_slice(&data[first..to_write]);
        }

        tail = (tail + to_write) % cap_plus_one;
        self.inner.tail.store(tail, Ordering::Release);
        to_write
    }
}

impl SpscConsumer {
    /// Jumlah sample yang tersedia untuk dibaca.
    pub fn len(&self) -> usize {
        let head = self.inner.head.load(Ordering::Relaxed);
        let tail = self.inner.tail.load(Ordering::Acquire);
        (tail + self.inner.capacity + 1 - head) % (self.inner.capacity + 1)
    }

    /// Kapasitas total buffer dalam sample.
    pub fn capacity(&self) -> usize {
        self.inner.capacity
    }

    /// Rasio isi buffer saat ini (`0.0` = kosong, `1.0` = penuh).
    pub fn fill_ratio(&self) -> f32 {
        self.len() as f32 / self.inner.capacity as f32
    }

    /// Baca sebanyak mungkin sample ke `out` tanpa blocking.
    /// Mengembalikan jumlah sample yang terbaca.
    pub fn pop_slice(&mut self, out: &mut [f32]) -> usize {
        let cap_plus_one = self.inner.capacity + 1;
        let mut head = self.inner.head.load(Ordering::Relaxed);
        let tail = self.inner.tail.load(Ordering::Acquire);

        let available = (tail + cap_plus_one - head) % cap_plus_one;
        let to_read = out.len().min(available);
        if to_read == 0 {
            return 0;
        }

        // SAFETY: hanya `SpscConsumer` yang membaca dari `[head .. head + to_read)`.
        let buf = unsafe { &*self.inner.buf.get() };
        let first = to_read.min(cap_plus_one - head);
        out[..first].copy_from_slice(&buf[head..head + first]);
        if to_read > first {
            let second = to_read - first;
            out[first..to_read].copy_from_slice(&buf[0..second]);
        }

        head = (head + to_read) % cap_plus_one;
        self.inner.head.store(head, Ordering::Release);
        to_read
    }

    /// Buang seluruh isi buffer (berguna saat reset/reconnect).
    pub fn clear(&mut self) {
        let tail = self.inner.tail.load(Ordering::Acquire);
        self.inner.head.store(tail, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_pop_and_wrap_around() {
        let (mut tx, mut rx) = create_spsc(8);
        assert_eq!(rx.len(), 0);
        assert_eq!(tx.available_write(), 8);

        let written = tx.push_slice(&[1.0, 2.0, 3.0, 4.0, 5.0]);
        assert_eq!(written, 5);
        assert_eq!(rx.len(), 5);

        let mut out = [0.0; 3];
        assert_eq!(rx.pop_slice(&mut out), 3);
        assert_eq!(out, [1.0, 2.0, 3.0]);

        // Wrap around
        let written2 = tx.push_slice(&[6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0]);
        assert_eq!(written2, 6); // 2 tersisa + 6 baru = 8 penuh
        assert_eq!(tx.available_write(), 0);

        let mut out_all = [0.0; 8];
        assert_eq!(rx.pop_slice(&mut out_all), 8);
        assert_eq!(out_all, [4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0]);
        assert_eq!(rx.len(), 0);
    }

    #[test]
    fn cross_thread_spsc_integrity() {
        let (mut tx, mut rx) = create_spsc(256);
        let total = 20_000usize;

        let producer = std::thread::spawn(move || {
            let mut next = 0usize;
            while next < total {
                let batch_end = (next + 37).min(total);
                let chunk: Vec<f32> = (next..batch_end).map(|i| i as f32).collect();
                let pushed = tx.push_slice(&chunk);
                next += pushed;
                if pushed == 0 {
                    std::thread::yield_now();
                }
            }
        });

        let mut received = Vec::with_capacity(total);
        let mut buf = [0.0f32; 29];
        while received.len() < total {
            let n = rx.pop_slice(&mut buf);
            if n > 0 {
                received.extend_from_slice(&buf[..n]);
            } else {
                std::thread::yield_now();
            }
        }

        producer.join().unwrap();
        for (idx, val) in received.iter().enumerate() {
            assert_eq!(*val, idx as f32);
        }
    }
}
