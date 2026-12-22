;; Runs an event that is an operation and answers with the reply. Any other
;; event, which gives an error, it puts after the text PREFIX, closes the
;; brace and runs that: it stores what it hears, or sends it on. The four
;; digits at DIGITS, unless that is 0, count what it stored.
(module
  (import "voxelcraft" "call" (func $call (param i32 i32) (result i32)))
  (import "voxelcraft" "read" (func $read (param i32 i32) (result i32)))
  (import "voxelcraft" "answer" (func $answer (param i32 i32)))
  (memory (export "memory") 40)
  (data (i32.const 8192) "PREFIX")
  (global $count (mut i32) (i32.const 0))
  (func $digit (param $i i32) (param $unit i32)
    (i32.store8
      (i32.add (i32.const DIGITS) (local.get $i))
      (i32.add (i32.const 48) (i32.rem_u (i32.div_u (global.get $count) (local.get $unit)) (i32.const 10)))))
  (func (export "vc_api") (result i32) (i32.const 1))
  (func (export "vc_init"))
  (func (export "vc_event") (param $len i32)
    (local $at i32) (local $reply i32)
    (local.set $at (i32.add (i32.const 8192) (i32.const LENGTH)))
    (local.set $len (call $read (local.get $at) (local.get $len)))
    (local.set $reply
      (call $read (i32.const 1114112) (call $call (local.get $at) (local.get $len))))
    ;; {"error": rather than {"ok":
    (if (i32.eq (i32.load8_u (i32.const 1114114)) (i32.const 101))
      (then
        (i32.store8 (i32.add (local.get $at) (local.get $len)) (i32.const 125))
        (if (i32.const DIGITS)
          (then
            (call $digit (i32.const 0) (i32.const 1000))
            (call $digit (i32.const 1) (i32.const 100))
            (call $digit (i32.const 2) (i32.const 10))
            (call $digit (i32.const 3) (i32.const 1))
            (global.set $count (i32.add (global.get $count) (i32.const 1)))))
        (drop
          (call $call
            (i32.const 8192)
            (i32.add (i32.add (i32.const LENGTH) (local.get $len)) (i32.const 1))))))
    (call $answer (i32.const 1114112) (local.get $reply))))
