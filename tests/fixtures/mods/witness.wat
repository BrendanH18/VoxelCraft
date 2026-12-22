;; Like puppet.wat, runs an event with an "op" as an operation and answers
;; with the reply. Any other event it stores under the next of the keys
;; 0000, 0001, ..., as recorder.wat does.
(module
  (import "voxelcraft" "call" (func $call (param i32 i32) (result i32)))
  (import "voxelcraft" "read" (func $read (param i32 i32) (result i32)))
  (import "voxelcraft" "answer" (func $answer (param i32 i32)))
  (memory (export "memory") 40)
  (data (i32.const 8192) "{\"op\":\"storage.set\",\"key\":\"0000\",\"value\":")
  ;; Where the event goes, after those 41 bytes, and the reply.
  (global $event i32 (i32.const 8233))
  (global $reply i32 (i32.const 1200000))
  (global $count (mut i32) (i32.const 0))
  (func $digit (param $at i32) (param $unit i32)
    (i32.store8
      (local.get $at)
      (i32.add (i32.const 48) (i32.rem_u (i32.div_u (global.get $count) (local.get $unit)) (i32.const 10)))))
  (func (export "vc_api") (result i32) (i32.const 1))
  (func (export "vc_init"))
  (func (export "vc_event") (param $len i32)
    (local $n i32)
    (local.set $len (call $read (global.get $event) (local.get $len)))
    (local.set $n (call $read (global.get $reply) (call $call (global.get $event) (local.get $len))))
    ;; {"error":"the request has no \"op\""} is 37 bytes, with "the requ" at 10.
    (if (i32.or
          (i32.ne (local.get $n) (i32.const 37))
          (i64.ne (i64.load (i32.add (global.get $reply) (i32.const 10))) (i64.const 0x7571657220656874)))
      (then (call $answer (global.get $reply) (local.get $n)) (return)))
    (i32.store8 (i32.add (global.get $event) (local.get $len)) (i32.const 125))
    (call $digit (i32.const 8219) (i32.const 1000))
    (call $digit (i32.const 8220) (i32.const 100))
    (call $digit (i32.const 8221) (i32.const 10))
    (call $digit (i32.const 8222) (i32.const 1))
    (global.set $count (i32.add (global.get $count) (i32.const 1)))
    (drop (call $call (i32.const 8192) (i32.add (local.get $len) (i32.const 42))))))
