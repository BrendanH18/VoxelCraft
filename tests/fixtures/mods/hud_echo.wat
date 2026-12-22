;; Client code that shows what it hears. Runs REQUESTS in vc_init, each ended
;; by a zero and all of them by another, and puts every event it gets in the
;; HUD: the lists 0000, 0001, ... each hold a stone with the event as its
;; custom_data.
(module
  (import "voxelcraft" "call" (func $call (param i32 i32) (result i32)))
  (import "voxelcraft" "read" (func $read (param i32 i32) (result i32)))
  (memory (export "memory") 40)
  (data (i32.const 16) "}}}]}")
  (data (i32.const 1024) "{\"op\":\"hud.set\",\"id\":\"0000\",\"elements\":[{\"type\":\"item\",\"item\":{\"id\":\"stone\",\"components\":{\"minecraft:custom_data\":")
  (data (i32.const 65536) "REQUESTS")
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
    (local $at i32)
    (local.set $at (i32.const 65536))
    (block $end
      (loop $next
        (br_if $end (i32.eqz (call $len (local.get $at))))
        (drop (call $call (local.get $at) (call $len (local.get $at))))
        (local.set $at (i32.add (i32.add (local.get $at) (call $len (local.get $at))) (i32.const 1)))
        (br $next))))
  (func (export "vc_event") (param $len i32)
    (local $at i32)
    (local $end i32)
    (local.set $at (i32.add (i32.const 1024) (call $len (i32.const 1024))))
    (local.set $end (i32.add (local.get $at) (call $read (local.get $at) (local.get $len))))
    (i32.store (local.get $end) (i32.load (i32.const 16)))
    (i32.store8 offset=4 (local.get $end) (i32.load8_u (i32.const 20)))
    (call $digit (i32.const 1046) (i32.const 1000))
    (call $digit (i32.const 1047) (i32.const 100))
    (call $digit (i32.const 1048) (i32.const 10))
    (call $digit (i32.const 1049) (i32.const 1))
    (global.set $count (i32.add (global.get $count) (i32.const 1)))
    (drop
      (call $call (i32.const 1024) (i32.sub (i32.add (local.get $end) (i32.const 5)) (i32.const 1024))))
    ;; The next event may be shorter.
    (memory.fill (local.get $at) (i32.const 0) (i32.sub (local.get $end) (local.get $at)))))
