# Built in besides SIMD

Always there, with no feature to turn on; each call is one instruction and a module that uses none of them is written as before.
Compiler: `compiler/src/builtins.rs`; declarations: `lang/gc.d.ts` and `lang/atomic.d.ts`; tests: `test/builtins.test.mjs`.

## Atomic instructions: `atomic.x(..)`

The lines of `compiler/src/atomic.table` (67 calls; `wtsc atomic-dts` writes `lang/atomic.d.ts` from it). They take any memory, shared
or not. After its own arguments a call takes an offset (a constant) and a memory, as `load_i32` does: `atomic.add_i32(address, 1, 8, memory)`.

| Call | Result | Instruction |
| --- | --- | --- |
| `atomic.load_W(address)` | T | `T.atomic.load`, `T.atomic.load8_u` .. |
| `atomic.store_W(address, value)` | | `T.atomic.store`, `T.atomic.store8` .. |
| `atomic.add_W` `sub_W` `and_W` `or_W` `xor_W` `xchg_W(address, value)` | T, what was there | `T.atomic.rmw.add`, `T.atomic.rmw8.add_u` .. |
| `atomic.cmpxchg_W(address, expected, replacement)` | T, what was there | `T.atomic.rmw.cmpxchg` .. |
| `atomic.notify(address, count)` | i32, how many woke | `memory.atomic.notify` |
| `atomic.wait32(address, expected: i32, timeoutNs: i64)` | i32: 0 woken, 1 not equal, 2 timed out | `memory.atomic.wait32` |
| `atomic.wait64(address, expected: i64, timeoutNs: i64)` | i32 | `memory.atomic.wait64` |
| `atomic.fence()` | | `atomic.fence` |

The widths `W`: `i32`, `i64` (the whole number); `u8`, `u16` (of an i32, read without a sign); `i64_u8`, `i64_u16`, `i64_u32` (of an
i64, read without a sign). An address is a multiple of the width, or the instruction traps.

- `wait32` and `wait64` trap on a memory that is not shared, so they are refused unless the memory is declared shared. No declaration
  says that yet (`Compiler::memory_is_shared` is the one place that answers): today they are always refused, by name.
- Binaryen: `--enable-threads` for a module that has them (the compiler's own list, `features.rs`, has it), never `--all-features`.

## `i31`

31 bits in a reference (`(ref null i31)`), with no object behind it.

| Call | Result | Instruction |
| --- | --- | --- |
| `i31(x: i32)` | `i31` | `ref.i31` (the top bit of x is dropped) |
| `i31.get_s(v)`, `i31.get_u(v)` | `i32` | `i31.get_s`, `i31.get_u` (trap on null) |

`i31` is the type of a local, a parameter, a result, a field and what an array holds (`i31[]`); `i31 | null` is the same Wasm type and
null is what a field or a place of an array starts as. It goes where `unknown` is needed; `x as i31` (`ref.cast`, traps on another
thing) and `is<i31>(x)` (`ref.test`) lead back. Two are compared with `==` (`ref.eq`). JavaScript gives and gets a number. Not there or not tried:
a variable at the top that starts as `i31(..)`, `typeId<i31>()`, a parameter of a function of another module.

## Sign extension

`extend8_s(x)`, `extend16_s(x)`: `i32.extend8_s` .. `i64.extend16_s`, by the type of x. `extend32_s(x: i64)`: `i64.extend32_s`.
The compiler itself never extended a sign by shifts (narrow loads are `load8_s`, packed arrays `array.get_s`, `i64(x)` is
`i64.extend_i32_s`), so nothing that it wrote before changed.

## `memory_size`, `memory_grow`

`memory_size(memory?)`: `memory.size`, in pages of 64 KiB. `memory_grow(pages, memory?)`: `memory.grow`, the pages before or -1.
The memory is the last argument where the module has several, as of `memory_fill`. (Named with `_`, as `memory_copy` is: `memory` is
what a source usually calls its memory, so a namespace `memory` would be hidden by it.)

## Branch hints: `likely(c)`, `unlikely(c)`

The value is the condition itself. As the test of an `if`, a `?:`, a `while`, a `do .. while` or a `for`, the branch gets the
annotation `(@metadata.code.branch_hint "\01")` (or `"\00"`); for the test of a `while` or a `for` it is on the `br_if` that leaves the
loop, so `likely` is written there as `"\00"`. Anywhere else it is the condition and nothing more. Advice only: results are the same.
Binaryen 132 reads the annotation and writes the section `metadata.code.branch_hint` with no flag for it (there is none), and keeps it
through `-O3` where the branch itself is kept. A test wrapped in `likely(..)` does not narrow (`if (likely(x != null))`).

## `i64` and JavaScript

An exported function with an `i64` parameter or result takes and gives a BigInt (`mix(1n, 2n)`); a number given for one is a TypeError.
