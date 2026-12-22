;; Runs every event it is handed as an operation and answers with the reply:
;; a test posts {"op": ..., ...} and reads what the mod got.
(module
  (import "voxelcraft" "call" (func $call (param i32 i32) (result i32)))
  (import "voxelcraft" "read" (func $read (param i32 i32) (result i32)))
  (import "voxelcraft" "answer" (func $answer (param i32 i32)))
  (memory (export "memory") 40)
  (func (export "vc_api") (result i32) (i32.const 1))
  (func (export "vc_init"))
  (func (export "vc_event") (param $len i32)
    (local.set $len (call $read (i32.const 0) (local.get $len)))
    (local.set $len (call $read (i32.const 0) (call $call (i32.const 0) (local.get $len))))
    (call $answer (i32.const 0) (local.get $len))))
