// *******************************************************************************
// Copyright (c) 2026 Contributors to the Eclipse Foundation
//
// See the NOTICE file(s) distributed with this work for additional
// information regarding copyright ownership.
//
// This program and the accompanying materials are made available under the
// terms of the Apache License Version 2.0 which is available at
// https://www.apache.org/licenses/LICENSE-2.0
//
// SPDX-License-Identifier: Apache-2.0
// *******************************************************************************

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

#[derive(Debug, Clone)]
pub struct HealthEvent {
    pub timestamp: Instant,
    pub status: HealthStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthStatus {
    Alive,
    CheckpointReported,
}

use std::cell::UnsafeCell;

/// Simple lock-free ring buffer with fixed capacity
pub struct RingBuffer<const N: usize> {
    buffer: UnsafeCell<Vec<Option<HealthEvent>>>,
    write_idx: AtomicUsize,
    read_idx: AtomicUsize,
}

impl<const N: usize> RingBuffer<N> {
    pub fn new() -> Self {
        let mut buffer = Vec::with_capacity(N);
        for _ in 0..N {
            buffer.push(None);
        }

        Self {
            buffer: UnsafeCell::new(buffer),
            write_idx: AtomicUsize::new(0),
            read_idx: AtomicUsize::new(0),
        }
    }

    pub fn try_enqueue(&self, event: HealthEvent) -> bool {
        let write = self.write_idx.load(Ordering::Acquire);
        let read = self.read_idx.load(Ordering::Acquire);

        let next_write = (write + 1) % N;

        // Buffer full check
        if next_write == read {
            return false;
        }

        // SAFETY: We're using UnsafeCell for interior mutability
        // Only the enqueue function writes to slots, and each write index is used only once
        unsafe {
            let buffer = &mut *self.buffer.get();
            buffer[write] = Some(event);
        }

        self.write_idx.store(next_write, Ordering::Release);
        true
    }

    pub fn try_dequeue(&self) -> Option<HealthEvent> {
        let write = self.write_idx.load(Ordering::Acquire);
        let read = self.read_idx.load(Ordering::Acquire);

        // Buffer empty check
        if read == write {
            return None;
        }

        // SAFETY: Using UnsafeCell for interior mutability
        // Only the dequeue function reads/takes from slots, and each read index is used only once
        let event = unsafe {
            let buffer = &mut *self.buffer.get();
            buffer[read].take()
        };

        let next_read = (read + 1) % N;
        self.read_idx.store(next_read, Ordering::Release);

        event
    }
}

unsafe impl<const N: usize> Send for RingBuffer<N> {}
unsafe impl<const N: usize> Sync for RingBuffer<N> {}

/// Manages checkpoint reading for multiple applications
pub struct CheckpointReader {
    buffers: HashMap<String, Arc<RingBuffer<128>>>,
}

impl CheckpointReader {
    pub fn new(app_ids: Vec<String>) -> Self {
        let buffers = app_ids
            .into_iter()
            .map(|id| (id, Arc::new(RingBuffer::new())))
            .collect();

        Self { buffers }
    }

    /// Get ring buffer for application (for applications to write to)
    pub fn get_buffer(&self, app_id: &str) -> Option<Arc<RingBuffer<128>>> {
        self.buffers.get(app_id).cloned()
    }

    /// Read all pending checkpoints for an application
    pub fn read_checkpoints(&self, app_id: &str) -> Vec<HealthEvent> {
        let mut events = Vec::new();

        if let Some(buffer) = self.buffers.get(app_id) {
            while let Some(event) = buffer.try_dequeue() {
                events.push(event);
            }
        }

        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ring_buffer_basic() {
        let buffer: RingBuffer<4> = RingBuffer::new();

        let event1 = HealthEvent {
            timestamp: Instant::now(),
            status: HealthStatus::Alive,
        };

        assert!(buffer.try_enqueue(event1.clone()));

        let dequeued = buffer.try_dequeue().unwrap();
        assert_eq!(dequeued.status, HealthStatus::Alive);

        assert!(buffer.try_dequeue().is_none());
    }

    #[test]
    fn test_ring_buffer_full() {
        let buffer: RingBuffer<3> = RingBuffer::new();

        let event = HealthEvent {
            timestamp: Instant::now(),
            status: HealthStatus::Alive,
        };

        // Fill buffer (capacity - 1 due to full check)
        assert!(buffer.try_enqueue(event.clone()));
        assert!(buffer.try_enqueue(event.clone()));

        // Should be full now
        assert!(!buffer.try_enqueue(event.clone()));

        // Dequeue one
        buffer.try_dequeue();

        // Should have space again
        assert!(buffer.try_enqueue(event.clone()));
    }

    #[test]
    fn test_checkpoint_reader() {
        let reader = CheckpointReader::new(vec!["app1".to_string(), "app2".to_string()]);

        let buffer1 = reader.get_buffer("app1").unwrap();
        let event = HealthEvent {
            timestamp: Instant::now(),
            status: HealthStatus::CheckpointReported,
        };

        buffer1.try_enqueue(event);

        let events = reader.read_checkpoints("app1");
        assert_eq!(events.len(), 1);

        // Should be empty now
        let events = reader.read_checkpoints("app1");
        assert_eq!(events.len(), 0);
    }
}
