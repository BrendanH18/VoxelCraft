;; Subscribes with the request SUBSCRIBE, stores every event it gets under
;; the next of the keys 0000, 0001, ... and answers ANSWER if that isn't
;; empty. The first key comes after the ones stored in earlier sessions.
(module
  (import "voxelcraft" "call" (func $call (param i32 i32) (result i32)))
  (import "voxelcraft" "read" (func $read (param i32 i32) (result i32)))
  (import "voxelcraft" "answer" (func $answer (param i32 i32)))
  (memory (export "memory") 40)
  ;; Each text ends with the zero after it.
  (data (i32.const 16) "SUBSCRIBE")
  (data (i32.const 4096) "ANSWER")
  (data (i32.const 6144) "{\"op\":\"storage.keys\"}")
  (data (i32.const 8192) "{\"op\":\"storage.set\",\"key\":\"0000\",\"value\":")
  (global $prefix i32 (i32.const 41))
  (global $count (mut i32) (i32.const 0))
  (func $len (param $at i32) (result i32)
    (local $n i32)
    (block $end
      (loop $next
        (br_if $end (i32.eqz (i32.load8_u (i32.add (local.get $at) (local.get $n)))))
        (local.set $n (i32.add (local.get $n) (i32.const 1)))
        (br $next)))
    (local.get $n))
  (func $digit (param $at i32) (param $unit i32)
    (i32.store8
      (local.get $at)
      (i32.add (i32.const 48) (i32.rem_u (i32.div_u (global.get $count) (local.get $unit)) (i32.const 10)))))
  (func (export "vc_api") (result i32) (i32.const 1))
  (func (export "vc_init")
    (local $n i32)
    (drop (call $call (i32.const 16) (call $len (i32.const 16))))
    ;; {"ok":["0000","0001"]}: two quotes for each key, after the first two.
    (local.set $n
      (call $read (i32.const 65536) (call $call (i32.const 6144) (call $len (i32.const 6144)))))
    (block $end
      (loop $next
        (br_if $end (i32.eqz (local.get $n)))
        (local.set $n (i32.sub (local.get $n) (i32.const 1)))
        (if (i32.eq (i32.load8_u (i32.add (i32.const 65536) (local.get $n))) (i32.const 34))
          (then (global.set $count (i32.add (global.get $count) (i32.const 1)))))
        (br $next)))
    (global.set $count (i32.sub (i32.div_u (global.get $count) (i32.const 2)) (i32.const 1))))
  (func (export "vc_event") (param $len i32)
    (local $at i32)
    (local.set $at (i32.add (i32.const 8192) (global.get $prefix)))
    (local.set $len (call $read (local.get $at) (local.get $len)))
    (i32.store8 (i32.add (local.get $at) (local.get $len)) (i32.const 125))
    (call $digit (i32.const 8219) (i32.const 1000))
    (call $digit (i32.const 8220) (i32.const 100))
    (call $digit (i32.const 8221) (i32.const 10))
    (call $digit (i32.const 8222) (i32.const 1))
    (global.set $count (i32.add (global.get $count) (i32.const 1)))
    (drop
      (call $call
        (i32.const 8192)
        (i32.add (i32.add (global.get $prefix) (local.get $len)) (i32.const 1))))
    (if (i32.load8_u (i32.const 4096))
      (then (call $answer (i32.const 4096) (call $len (i32.const 4096)))))))
