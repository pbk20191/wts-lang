// The atomic instructions of WebAssembly TypeScript. Written by `wtsc atomic-dts` from compiler/src/atomic.table: not by hand. docs/builtins.md says more.
declare namespace atomic {
  /** i32.atomic.load */
  function load_i32(address: i32, offset?: i32 | Memory, memory?: Memory): i32;
  /** i64.atomic.load */
  function load_i64(address: i32, offset?: i32 | Memory, memory?: Memory): i64;
  /** i32.atomic.load8_u */
  function load_u8(address: i32, offset?: i32 | Memory, memory?: Memory): i32;
  /** i32.atomic.load16_u */
  function load_u16(address: i32, offset?: i32 | Memory, memory?: Memory): i32;
  /** i64.atomic.load8_u */
  function load_i64_u8(address: i32, offset?: i32 | Memory, memory?: Memory): i64;
  /** i64.atomic.load16_u */
  function load_i64_u16(address: i32, offset?: i32 | Memory, memory?: Memory): i64;
  /** i64.atomic.load32_u */
  function load_i64_u32(address: i32, offset?: i32 | Memory, memory?: Memory): i64;
  /** i32.atomic.store */
  function store_i32(address: i32, value: i32, offset?: i32 | Memory, memory?: Memory): void;
  /** i64.atomic.store */
  function store_i64(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): void;
  /** i32.atomic.store8 */
  function store_u8(address: i32, value: i32, offset?: i32 | Memory, memory?: Memory): void;
  /** i32.atomic.store16 */
  function store_u16(address: i32, value: i32, offset?: i32 | Memory, memory?: Memory): void;
  /** i64.atomic.store8 */
  function store_i64_u8(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): void;
  /** i64.atomic.store16 */
  function store_i64_u16(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): void;
  /** i64.atomic.store32 */
  function store_i64_u32(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): void;
  /** i32.atomic.rmw.add */
  function add_i32(address: i32, value: i32, offset?: i32 | Memory, memory?: Memory): i32;
  /** i64.atomic.rmw.add */
  function add_i64(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): i64;
  /** i32.atomic.rmw8.add_u */
  function add_u8(address: i32, value: i32, offset?: i32 | Memory, memory?: Memory): i32;
  /** i32.atomic.rmw16.add_u */
  function add_u16(address: i32, value: i32, offset?: i32 | Memory, memory?: Memory): i32;
  /** i64.atomic.rmw8.add_u */
  function add_i64_u8(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): i64;
  /** i64.atomic.rmw16.add_u */
  function add_i64_u16(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): i64;
  /** i64.atomic.rmw32.add_u */
  function add_i64_u32(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): i64;
  /** i32.atomic.rmw.sub */
  function sub_i32(address: i32, value: i32, offset?: i32 | Memory, memory?: Memory): i32;
  /** i64.atomic.rmw.sub */
  function sub_i64(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): i64;
  /** i32.atomic.rmw8.sub_u */
  function sub_u8(address: i32, value: i32, offset?: i32 | Memory, memory?: Memory): i32;
  /** i32.atomic.rmw16.sub_u */
  function sub_u16(address: i32, value: i32, offset?: i32 | Memory, memory?: Memory): i32;
  /** i64.atomic.rmw8.sub_u */
  function sub_i64_u8(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): i64;
  /** i64.atomic.rmw16.sub_u */
  function sub_i64_u16(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): i64;
  /** i64.atomic.rmw32.sub_u */
  function sub_i64_u32(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): i64;
  /** i32.atomic.rmw.and */
  function and_i32(address: i32, value: i32, offset?: i32 | Memory, memory?: Memory): i32;
  /** i64.atomic.rmw.and */
  function and_i64(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): i64;
  /** i32.atomic.rmw8.and_u */
  function and_u8(address: i32, value: i32, offset?: i32 | Memory, memory?: Memory): i32;
  /** i32.atomic.rmw16.and_u */
  function and_u16(address: i32, value: i32, offset?: i32 | Memory, memory?: Memory): i32;
  /** i64.atomic.rmw8.and_u */
  function and_i64_u8(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): i64;
  /** i64.atomic.rmw16.and_u */
  function and_i64_u16(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): i64;
  /** i64.atomic.rmw32.and_u */
  function and_i64_u32(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): i64;
  /** i32.atomic.rmw.or */
  function or_i32(address: i32, value: i32, offset?: i32 | Memory, memory?: Memory): i32;
  /** i64.atomic.rmw.or */
  function or_i64(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): i64;
  /** i32.atomic.rmw8.or_u */
  function or_u8(address: i32, value: i32, offset?: i32 | Memory, memory?: Memory): i32;
  /** i32.atomic.rmw16.or_u */
  function or_u16(address: i32, value: i32, offset?: i32 | Memory, memory?: Memory): i32;
  /** i64.atomic.rmw8.or_u */
  function or_i64_u8(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): i64;
  /** i64.atomic.rmw16.or_u */
  function or_i64_u16(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): i64;
  /** i64.atomic.rmw32.or_u */
  function or_i64_u32(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): i64;
  /** i32.atomic.rmw.xor */
  function xor_i32(address: i32, value: i32, offset?: i32 | Memory, memory?: Memory): i32;
  /** i64.atomic.rmw.xor */
  function xor_i64(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): i64;
  /** i32.atomic.rmw8.xor_u */
  function xor_u8(address: i32, value: i32, offset?: i32 | Memory, memory?: Memory): i32;
  /** i32.atomic.rmw16.xor_u */
  function xor_u16(address: i32, value: i32, offset?: i32 | Memory, memory?: Memory): i32;
  /** i64.atomic.rmw8.xor_u */
  function xor_i64_u8(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): i64;
  /** i64.atomic.rmw16.xor_u */
  function xor_i64_u16(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): i64;
  /** i64.atomic.rmw32.xor_u */
  function xor_i64_u32(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): i64;
  /** i32.atomic.rmw.xchg */
  function xchg_i32(address: i32, value: i32, offset?: i32 | Memory, memory?: Memory): i32;
  /** i64.atomic.rmw.xchg */
  function xchg_i64(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): i64;
  /** i32.atomic.rmw8.xchg_u */
  function xchg_u8(address: i32, value: i32, offset?: i32 | Memory, memory?: Memory): i32;
  /** i32.atomic.rmw16.xchg_u */
  function xchg_u16(address: i32, value: i32, offset?: i32 | Memory, memory?: Memory): i32;
  /** i64.atomic.rmw8.xchg_u */
  function xchg_i64_u8(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): i64;
  /** i64.atomic.rmw16.xchg_u */
  function xchg_i64_u16(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): i64;
  /** i64.atomic.rmw32.xchg_u */
  function xchg_i64_u32(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): i64;
  /** i32.atomic.rmw.cmpxchg */
  function cmpxchg_i32(address: i32, expected: i32, replacement: i32, offset?: i32 | Memory, memory?: Memory): i32;
  /** i64.atomic.rmw.cmpxchg */
  function cmpxchg_i64(address: i32, expected: i64, replacement: i64, offset?: i32 | Memory, memory?: Memory): i64;
  /** i32.atomic.rmw8.cmpxchg_u */
  function cmpxchg_u8(address: i32, expected: i32, replacement: i32, offset?: i32 | Memory, memory?: Memory): i32;
  /** i32.atomic.rmw16.cmpxchg_u */
  function cmpxchg_u16(address: i32, expected: i32, replacement: i32, offset?: i32 | Memory, memory?: Memory): i32;
  /** i64.atomic.rmw8.cmpxchg_u */
  function cmpxchg_i64_u8(address: i32, expected: i64, replacement: i64, offset?: i32 | Memory, memory?: Memory): i64;
  /** i64.atomic.rmw16.cmpxchg_u */
  function cmpxchg_i64_u16(address: i32, expected: i64, replacement: i64, offset?: i32 | Memory, memory?: Memory): i64;
  /** i64.atomic.rmw32.cmpxchg_u */
  function cmpxchg_i64_u32(address: i32, expected: i64, replacement: i64, offset?: i32 | Memory, memory?: Memory): i64;
  /** memory.atomic.notify */
  function notify(address: i32, count: i32, offset?: i32 | Memory, memory?: Memory): i32;
  /** memory.atomic.wait32 */
  function wait32(address: i32, expected: i32, timeoutNs: i64, offset?: i32 | Memory, memory?: Memory): i32;
  /** memory.atomic.wait64 */
  function wait64(address: i32, expected: i64, timeoutNs: i64, offset?: i32 | Memory, memory?: Memory): i32;
  /** atomic.fence */
  function fence(): void;
}
