;; Runs each request of INIT when it starts. For every event it gets it
;; stores the event, then runs each request of RUN and stores each reply,
;; under the next of the keys 0000, 0001, ...; then it answers ANSWER if that
;; isn't empty and does THEN. Lists of requests are texts that each end with
;; a zero, and end with one more.
(module
  (import "voxelcraft" "call" (func $call (param i32 i32) (result i32)))
  (import "voxelcraft" "read" (func $read (param i32 i32) (result i32)))
  (import "voxelcraft" "answer" (func $answer (param i32 i32)))
  (memory (export "memory") 40)
  (data (i32.const 1024) "{\"op\":\"storage.set\",\"key\":\"0000\",\"value\":")
  (data (i32.const 1310720) "INIT")
  (data (i32.const 1572864) "RUN")
  (data (i32.const 1835008) "ANSWER")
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
  ;; Stores the text of $len bytes the game has ready for it.
  (func $keep (param $len i32)
    (local $at i32)
    (local.set $at (i32.add (i32.const 1024) (global.get $prefix)))
    (local.set $len (call $read (local.get $at) (local.get $len)))
    (i32.store8 (i32.add (local.get $at) (local.get $len)) (i32.const 125))
    (call $digit (i32.const 1051) (i32.const 1000))
    (call $digit (i32.const 1052) (i32.const 100))
    (call $digit (i32.const 1053) (i32.const 10))
    (call $digit (i32.const 1054) (i32.const 1))
    (global.set $count (i32.add (global.get $count) (i32.const 1)))
    (drop
      (call $call
        (i32.const 1024)
        (i32.add (i32.add (global.get $prefix) (local.get $len)) (i32.const 1)))))
  (func $each (param $at i32) (param $keep i32)
    (local $n i32)
    (local $got i32)
    (block $end
      (loop $next
        (local.set $n (call $len (local.get $at)))
        (br_if $end (i32.eqz (local.get $n)))
        (local.set $got (call $call (local.get $at) (local.get $n)))
        (if (local.get $keep) (then (call $keep (local.get $got))))
        (local.set $at (i32.add (i32.add (local.get $at) (local.get $n)) (i32.const 1)))
        (br $next))))
  (func (export "vc_api") (result i32) (i32.const 1))
  (func (export "vc_init") (call $each (i32.const 1310720) (i32.const 0)))
  (func (export "vc_event") (param $len i32)
    (call $keep (local.get $len))
    (call $each (i32.const 1572864) (i32.const 1))
    (if (i32.load8_u (i32.const 1835008))
      (then (call $answer (i32.const 1835008) (call $len (i32.const 1835008)))))
    (;THEN;)))
