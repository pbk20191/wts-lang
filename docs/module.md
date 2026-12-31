# The module itself: results, tail calls, globals, tables, tags, memories, data (2026-12-30)

Code: `compiler/src/module.rs`. Tests: `test/module.test.mjs`. Declarations: the end of `lang/gc.d.ts`.

Everything here is built in (no flag), but tags, which need `exceptions` or `exceptionsLegacy` as `throw` and `try` do.
Binaryen is told `--enable-multivalue --enable-tail-call --enable-extended-const --enable-reference-types` by
`wtsc binaryen-flags` already (`features.rs`, `BUILT_IN`); nothing was added to that list.
A module that uses none of these forms is written byte for byte as before (held against three fixtures).

## The forms

| written | what it is in Wasm |
|---|---|
| `function f(): [i32, f64]` | a function with two results |
| `return [a, b];` | the values, then `return` |
| `const [a, b] = f(x);` (also `let`, and `[, b]`) | the call, then `local.set` of each; an empty place is `drop` |
| `return tailcall(f(x));` | `return_call`, `return_call_ref`, `return_call_indirect` |
| `export let n: i32;` / `export const k: i32;` in a `.d.wts` | an imported global, mutable / immutable |
| `global_set(n, v)` | `global.set` of an imported mutable global |
| `let total: Exported<i32> = 5;` | `(global $total (export "total") (mut i32) ..)` |
| `const t: Table<(x: i32) => i32> = [f, g];` | a table of `(ref null $bare.N)` and an active segment of elements |
| `Table<F, 4, 8>`, `Table<externref, 2> = []`, `Table<unknown, 2> = []` | places at first and at most; tables of `externref`, `anyref` |
| `t[i](x)` | `call_indirect $t (type $bare.N)` |
| `const S: ElemSegment<(x: i32) => i32> = [f, g];` | a passive segment of elements `$elem.N` |
| `table_get(t, i)` `table_set(t, i, v)` `table_size(t)` `table_grow(t, n, v?)` `table_fill(t, i, v, n)` `table_copy(to, i, from, j, n)` `table_init(t, S, to, from, n)` `elem_drop(S)` | the instruction of that name |
| `const Oops = new Tag<[i32, f64]>();` | `(tag $Oops (param i32 f64))` |
| `throw Oops.with(1, 2.5);` | `(throw $Oops ..)` |
| `catch (e) { const [a, b] = Oops.caught(e); .. }` | `try_table (catch $Oops ..)`; with `exceptionsLegacy` `try .. catch $Oops` |
| `const heap = new Memory(1, 4);` | `(memory $heap 1 4)` |
| `function boot(): Start { .. }` | called by the start function `$wts.start` |
| `const T: DataSegment<f32> = data_at(memory, 1024, [..]);` | an active data segment |
| `let d: i32 = base * 2 + 4;` (`base` an imported `const`) | `(global $d (mut i32) (i32.add (i32.mul (global.get $base) ..) ..))` |

`Exported<T>` (`type Exported<T> = T`) is the one word for "the module exports it under its name": on a variable, a table
(`Exported<Table<F>>`), a tag (`Exported<Tag<[i32]>>`), a memory (`Exported<Memory>`). `export` alone stays what it was: other files
of the program may import the name. Two exports of one name are refused.

## Several results

- The type `[A, B]` stands as the result of a function: top-level (also generic, `function f<T>(x: T): [T, i32]`), a method, an
  arrow function, a function type (`(a: i32) => [i32, i32]`, bare or in `Closure<..>`, also as the bound of `F extends`), a
  method of an interface, and a function of a declared module.
  Each value is a number, a bool or a reference. One value is its type alone (`[i32]` is refused).
- `return [a, b]` writes the values; `return g(x)` hands on the results of a function with the same types.
- A call of such a function stands in `const [a, b] = f(x)`, in `[a, p.v, arr[i]] = f(x)` (places that are there already: the
  values go to temporaries, then to the places from left to right), after `return`, or alone as a statement (the values are dropped).
- Nothing else holds several values: a variable (`const t = f()`), a field, a parameter, an array, a function type are refused
  ("several values are the result of a function, taken apart where it is called"). No struct and no array is ever made for them.
- JavaScript gets an array from an exported function and gives one (any iterable) from an imported one.
- A tuple as a type argument (`gen<[i32, i32]>`) stays refused: a type parameter is the type of one place.
- `return [a, b]` inside `try .. finally`: the values are computed into temporaries, the `finally` runs, then they are returned,
  as one value is. `tailcall` there stays refused: the `finally` has to run after the callee, and a tail call has no "after".

## Tail calls

`return tailcall(f(x))` says it, and what it says is kept: a tail call is never made a plain one, and where none can be, the source is refused.

**A function that returns what it gives itself** needs no word (since 2026-12-31): `return sum(n - 1, a + n)` in `sum` is `return_call`, directly after
`return` or at an end of a `? :` there. The result is the same, the stack does not grow, and what an error's stack loses are lines of one function. It is a call
of the function by its name, of a method that nobody overrides, and of the same copy of a generic. Not inside any `try`. Write `tailcall` where the depth
matters: `return sum(n - 1, a) + n` is no such call any more and says nothing, `return tailcall(..)` would.

Every other call after `return` stays a plain one: it would take the caller out of the stack of an error.
What is called is a function or a method by name (`return_call`), a function value or a method of the table (`return_call_ref`),
or a place of a table (`return_call_indirect`). Refused: `tailcall` anywhere but directly after `return`; an argument that is no
call of Wasm (`i32(x)`, a built-in, arithmetic around the call); a result type that is not the caller's own; inside
`try .. finally` (the `finally` would not run). Inside a plain `try .. catch` it is taken: the frame is left, so the catch does not
see what the callee throws, as Wasm says.

## Loops with v128

```ts
const heap = new Memory(1, 1);
@view(4) class Floats { [i: i32]: f32; }
export function saxpy(to: i32, from: i32, k: f32, n: i32): void {
  const y = view<Floats>(to, n), x = view<Floats>(from, n);
  @vectorize for (let i = 0; i < n; i++) y[i] += k * x[i];
}
```

Before the loop as it is written stands one that does 4 rows a turn (2 of `f64` and `i64`); the rest is done by the loop as it is written. In Node 26, after `-O3`, 4,096 rows: the loop above
0.36 → 0.17 ns a row, a sum of `i32` 0.42 → 0.16 ns. The module is about 100 bytes larger for each.

- **It is never done silently**, for it is a second loop in the module, and **the word is kept**: a loop that cannot be written so is refused, with the reason.
- **The result is the same**, bit for bit (but for which NaN a NaN is). So a sum of `f32` or `f64` is refused: four sums at once are another order, and another result. Where that does not matter, write it with `f32x4`.
- **Where two views may overlap** the module looks before the first turn; when they lie less than 16 bytes apart, the loop as it is written does it all. Two rows of one view are looked at by the compiler: `x[i] = x[i - 1]` is refused.
- The head is `for (let i = a; i < n; i++)`. The body has `v[i] = ..` (also `+= -= *= /=`), `const x = ..` and, of `i32` and `i64`, `sum += ..`. A row is `v[i]`, `v[i + 1]` or `v[i - 1]`, of a view of `i32 i64 f32 f64` kept as they are read.
- What is computed: `+ - *`, `/` of floats, `& | ^ ~` and shifts by a number of whole numbers, `Math.sqrt abs floor ceil trunc min max`, `i` as an `i32`, and what is the same in every turn.
- Not for arrays: Wasm has no instruction that reads several places of an array at once. Not for memories of 64 bits yet.
- A row outside the memory traps in both, but the rows of the same turn before it are then not written. With `--debug-checks` only the loop as it is written is there, and each index is looked at.

## What a function says to the optimiser

```ts
@inline function mix(a: f64, b: f64, t: f64): f64 { return a + (b - a) * t; }
@noinline function rare(n: i32): i32 { return n * 31; }
@removable @idempotent declare function sine(x: f64): f64;
export function run(x: f64): f64 { sine(x); return mix(sine(x), 1.0, 0.5) + f64(rare(2)); }
```

Before a function, a method or a declared function (also in `declare module`), without parentheses. They become annotations of the text that Binaryen (132) reads; the
instructions that `wtsc` writes are the same with them or without, and an engine is told nothing.

| | Says | `wasm-opt` |
|---|---|---|
| `@inline` | write its body in the place of a call, also where it is large | from `-O2` on; a call through a table or a closure stays |
| `@noinline` | never do that: rare code out of a hot function, or a name to find in a profile | always |
| `@removable` | a call whose result nobody uses may go, with all it does | from `-O1` on |
| `@idempotent` | a second call with the same arguments does nothing and gives the same: one may serve for both | `-O3`, or `--local-cse` with `-O2` |

**The last two are promises, and nobody checks them.** Where one is not true, the program does something else after `wasm-opt` than before. They are for what comes from outside, whose body
Binaryen does not see (`Math.sin`); of a function of the module it knows by itself whether it has effects. `likely(c)` and `unlikely(c)` are the hints for a branch.
Binaryen writes the annotations into the binary, a few bytes each: `--strip-toolchain-annotations` as the last pass takes them out, but for those of imports.

## Globals of the border

- `export let n: i32;` and `export const k: f64;` in `declare module "host" { .. }` are imported globals, when the module has no
  binary (`--wasm`; with one, `foreign.rs` reads the type there). The types that cross: numbers, `bool`, `string`, `externref`,
  `unknown`, `i31`, `v128`. A class of ours is no type of another module.
- Reading is the name. Writing is `global_set(n, v)`, because TypeScript refuses an assignment to an imported name. A `const` is
  not written.
- `Exported<T>` on a `let` or `const` of ours with the same types. A `const` with it is an immutable global, not a folded constant.
- **Extended constant expressions**: a global whose first value is `+ - *` of numbers and imported `const` globals of its type
  (`i32`, `i64`) is written as a constant expression: no start code. Arithmetic of the source's own constants was folded to one
  number before and still is, so the feature shows only with an imported constant. The same expressions are taken as the address
  of active data.

## Tables

- The type of a place is a bare function type (`(ref null $bare.N)`, section 10 of `language.md`), `externref` or `unknown`.
  A place starts as a top-level function by name or `null`.
- **Tables of references** (2026-12-31): `const units: Table<P | null, 4, 8> = [];` is `(table $units 4 8 (ref null $P))`. A place holds an
  object of a class or an interface, an array, a string, a closure, a copy of a generic. It starts empty; `table_get` is
  `table.get` with no cast, a subclass needs none either. `Table<P, 4>` (without `| null`) is the same table: a place is tested for
  null where it is read, as one of an array is. Refused: such a table with places written out, and one that another module has too
  (`Exported`, or declared there) unless it holds strings or arrays of numbers: a class is a type of one module.
- `t[i](x)` is `call_indirect`: it traps on a null place and past the end. The arguments are evaluated before the index, as the
  instruction takes them.
- A table of functions of a declared module (`export const shared: Table<(x: i32) => i32, 2>;`) is `funcref` in the import, so a
  table that JavaScript made fits. `table_get` of it is `ref.cast` to the declared type, and `call_indirect` checks the type when
  it runs. A function of another module with the same plain type is called through it without a trap (see "Which types are the
  same in every module").
- A segment of elements that nothing names is still in the module.

## Tags

- A tag carries what its tuple says: `new Tag<[i32, f64]>()`, `new Tag<[]>()`. Of a declared module: `export const Fault: Tag<[i32]>;`.
- `catch (e) { const [a, b] = Oops.caught(e); .. }`: the first statement of the catch says the tag. This try catches that tag
  alone; an object thrown by `throw new E()`, another tag and an exception of JavaScript go past it (a try around it may catch
  them). `Oops.caught(e);` alone drops the values. `e` is not a value there.
- Several tags and everything else in one try: the catch is one chain,
  `catch (e) { if (A.is(e)) { const [x] = A.caught(e); .. } else if (B.is(e)) { .. } else { ..; throw e; } }`. Each arm is one
  catch clause in the order written; `A.caught(e)` as the first statement of its arm names the values (without it they are
  dropped). The last `else` is `catch_all`: it also gets objects thrown by `throw new E()`, other tags and exceptions of
  JavaScript (not traps). `throw e` there throws the very same thing again: `catch_all_ref` + `throw_ref`, with
  `exceptionsLegacy` `catch_all` + `rethrow`. Without an `else` what the chain does not name goes past. Nothing stands after the
  chain in the catch. The single-tag form above stays as it is.
- **`e as exnref`** (2026-12-31, feature `exceptions` only): what was caught, as a value of Wasm's own type: the tag with its values,
  an object that was thrown, an exception of JavaScript. null is in the type, as in `externref`.

  | Source | Wasm |
  |---|---|
  | `e as exnref` in an arm of a tag | the clause is `catch_ref` in place of `catch` |
  | `e as exnref` or `throw e` in the last `else` | `catch_all_ref` in place of `catch_all` |
  | `catch (e) { const x = e as exnref; .. }` (also `x = e as exnref`, `return e as exnref`) as the first statement | `catch_all_ref`: this try catches everything but traps |
  | `throw x` of an `exnref` | `throw_ref`: the very same thing goes on; null traps |

  It is kept in locals, fields, globals, arrays and tables, given to functions and got from them, and compared with null only. A
  catch of objects alone (none of the forms above) has the object, and `e as exnref` is refused there. JavaScript cannot be given
  one: a call from JavaScript of an exported function that takes or gives an `exnref` is a `TypeError` there.
- (Superseded for `exceptions` by the point above; still so with `exceptionsLegacy`.) `e` is no value in a catch by tags: `A.is(e)`, `A.caught(e)` and `throw e` (in the else) are its only uses; anything else is
  refused as an unknown name. It could be an `exnref` with `exceptions`, but the legacy form has no such value, so it is none.
- `try .. finally` in a module that has a tag: the `finally` runs for everything thrown through it (a tag, an object, an
  exception of JavaScript) and it is thrown on unchanged (`catch_all_ref`/`throw_ref`, legacy `catch_all`/`rethrow`). A module
  without tags keeps the older form, in which only `throw` of an object runs the `finally` (its bytes are not changed).
  **(superseded, owner 2026-12-30)** Every module has this form now, with tags or without: a `finally` runs for everything
  thrown through it and it goes on unchanged (`test/module.test.mjs`: an `Error` of JavaScript thrown by an imported function
  through a module that has no tag, both lowerings). A `catch (e)` of objects still takes only what `throw` of this language threw.
- `throw new E()` and `catch (e) { .. }` of objects are as before (the tag `$thrown`).
- JavaScript reads an exported tag: `e.is(exports.Oops)`, `e.getArg(exports.Oops, 0)`; and throws an imported one with
  `new WebAssembly.Exception(tag, [..])`.

## A memory of the module's own, and the start

- `const heap = new Memory(initialPages, maximumPages?)`; with other memories it needs `multiMemory` as a second import does.
  `load_*`, `store_*`, `memory_grow` name it as they name an imported one. `new SharedMemory(1, 4)` (feature `threads`) is `(memory 1 4
  shared)`: it always says how many pages at most.
- `function boot(): Start { .. }` (`type Start = void`): a function of the module that takes nothing. `$wts.start` calls each in
  the order of the source, after the arrays of the data segments are made. There is one start function in a module.

## Data: active, passive, array

| written | when it is in place | code |
|---|---|---|
| `const T: DataSegment<f32> = data_at(memory, 1024, [..]);` | when the module is made, before the start function | none |
| `const T: DataSegment<f32> = [..];` + `memory_init(T, to, from, length)` | where the source says | `memory.init` |
| `const T: readonly f32[] = [..];` | at the start, as a GC array | `array.new_data` in `$wts.start` |

Rules of active data:

1. Refused on a memory declared `SharedMemory`, also on one of our own: every module made on that memory would write the bytes again, over what
   another thread changed. Nothing needs it there; the form below does it once.
2. Taken on an imported plain memory and on a memory of the module's own.
3. The address is a constant expression: a number, a `const`, an imported `const` global of `i32`, and `+ - *` of them.
4. Past the end of the memory the module does not start (`WebAssembly.RuntimeError` at instantiation). Where the address is a
   number and the memory is our own, the compiler refuses it against the pages the memory starts with. An imported memory's size
   is the host's: not checked.
5. Two active segments of one memory that overlap are refused where both addresses are numbers (in Wasm the later would win).
6. Active data is written before the start function runs, in the order of the source.

Once for all Workers on a shared memory (`test/module.test.mjs`, the last test):

```ts
const INIT: DataSegment<i32> = [11, 22, 33];
const FLAG: i32 = 0, DATA: i32 = 16;
function boot(): Start {
  if (atomic.cmpxchg_i32(FLAG, 0, 1) == 0) {            // 0 -> 1: this one fills
    memory_init(INIT, DATA, 0, 12);
    atomic.store_i32(FLAG, 2);
    atomic.notify(FLAG, -1);
  } else {
    while (atomic.load_i32(FLAG) != 2) { atomic.wait32(FLAG, 1, i64(-1)); }   // the others wait until 2
  }
}
```

The page's main thread may not wait (`atomic.wait32` traps there in a browser): make the first module on a Worker, or spin.

### Measured (Node 26.12.1, Windows, wasm-opt 132 `-O2`, 20 runs after 5, median)

A table of f32 that a function reads. "active": own memory of 8 pages and `data_at`; "passive": the same memory,
`memory_init` + `data_drop` in a `Start` function; "array": `readonly f32[]`.

| table | form | module bytes | brotli | instantiate ms | compile + instantiate ms |
|---|---|---|---|---|---|
| 4 KiB | active | 4157 | 3614 | 0.008 | 0.011 |
| 4 KiB | passive + `memory_init` | 4182 | 3455 | 0.009 | 0.013 |
| 4 KiB | `array.new_data` | 4180 | 3640 | 0.002 | 0.006 |
| 256 KiB | active | 262207 | 180215 | 0.050 | 0.075 |
| 256 KiB | passive + `memory_init` | 262233 | 152755 | 0.051 | 0.077 |
| 256 KiB | `array.new_data` | 262231 | 181684 | 0.058 | 0.086 |

The three are within about 25 bytes and, for the two memory forms, within the noise of each other in time. The brotli numbers
differ by where the same bytes fall in the file, not by the form (the data is `sin` values; not looked at further). Not measured:
a browser, and a memory that is larger than the data by much (an active segment does not grow the cost with the memory's size).
So the choice is by meaning, not by cost: active where the memory is the module's or a plain one that is handed in empty,
passive where the memory is shared or the bytes are needed only sometimes, an array where the reader is GC code.

## Which types are the same in every module

Wasm compares types by structure, a recursion group at a time. wtsc wrote every type of a module into one group, so even
`(func (param i32) (result i32))` was a type of that module alone. Now:

- **Outside any group** (each a type by itself, before the group): a bare function type `$bare.N` whose parameters and results
  name no type of the module (numbers, `bool`, `externref`, `unknown`, `i31`, `v128`), and an array of numbers
  (`(array (mut i8 | i16 | i32 | i64 | f32 | f64))`). These are the same types as a hand-written `(type (func (param i32) (result i32)))`
  or `(type (array (mut f32)))` of any module: nothing to agree on but the text.
- **In the one group, as before**: classes and their tables, `VObject`, closures (`$fn.N.t`, `$clo.N`, `$env.N`), cells, arrays of
  references, function types that name one of those.
- So a function of another module with a plain signature is called through an imported `funcref` table and through a function
  reference handed either way (`export function apply(f: (x: i32) => i32, x: i32): i32;` in a declared module is taken now), with
  no trap; tested against a module written by hand, also after `wasm-opt -O2`.
- Binaryen 132: `-O2` (no `--closed-world`) left the plain types as single types and kept the module working against the other
  one; `wasm-merge` of the two gave one `(func (param i32) (result i32))` for both and the calls work. No flag was needed. Not
  looked at: `--closed-world` pipelines against a second module (they may rewrite types that are not on the border).
- Size: the two fixtures `generics` and `ui` are unchanged to the byte (raw and `-O2`); they have no such type.

(Superseded 2026-12-30 by the next section; kept as the record of the first decision.) **Classes are deliberately not split out.** The full version would write minimal groups (the strongly connected components
of the type graph, dependencies first, single types outside any `rec`). It was not done because it is unsound for classes as they
are: `class A { x: i32 = 0 }` and `class B { x: i32 = 0 }` would become one Wasm type, so `b instanceof A` would be true and a
cast between them would pass, inside one module. Today they differ only by their place in the group. Two separately compiled
modules that declare the same plain class therefore still do not exchange an instance without `--wasm` or `--shared`, and should
not by accident. Proposal: classes stay nominal by default (the module's group is the brand); a class that is meant to be the
same structural type everywhere says so in its declaration (a form such as `class P implements Structural`, not built), is
refused where another structural class of the module has the same fields, and only such classes, function types over them and
arrays of them go into minimal groups. Order rule for that version: members of a group sorted by class name, a table type right
after its class; compiler-numbered types never in a shared group.

## Classes of the same composition are one type (2026-12-30)

Owner's decision: structure is identity, as Wasm has it. `compiler/src/groups.rs` writes the type section.

**Minimal groups.** Every type of ours (classes, tables of methods, `VObject`, closures, their environments, cells, arrays of
references, function types) is written in the smallest recursion group that can hold it: the strongly connected component of the
graph of references (fields, elements, parameters, results, declared supertypes). A type that reaches itself by no way is written
alone, without `rec`. Groups come after what they refer to. Types copied from another module's binary stay as they are there.

**What counts** is what Wasm counts: final or open, the declared supertype, the fields in their order with their types (packed
`i8`/`i16` too), `readonly` or not, `| null` or not on a reference, and the types referred to, all the way down. Names of classes
and fields do not count.

**The order in a group** is found from the structure alone:

1. Each member gets a key: its text without the names of fields, the members of its group written `@`, and a type outside the
   group written as the hash of that type's own group and its place in it. Keys are refined by the keys of what a member refers
   to, in the order written, until nothing changes.
2. From each member with the smallest key the group is walked breadth first: the supertype, then the fields in their order. A
   subtype never comes before its supertype.
3. Each walk gives the text of the whole group. The smallest text is the group.

Two walks that give the same text give the same Wasm types, so a tie between them changes no identity; the compiler takes the
member it met first (files as they are imported, classes as they are written). The one case where that shows: a group whose
members cannot be told apart by structure at all (`class Ping { n: i32; to: Pong | null }`, `class Pong { n: i32; to: Ping | null }`).
Wasm still has two types there (the first and the second of the group), and nothing but the order of declaration says which
class is which. Two modules that declare such a ring in the same order agree; in the other order the import does not fit and
instantiation fails with a `LinkError` (tested). A field that differs ends it.

**Two classes of one module with the same composition** are one Wasm type. Both definitions are written (two equal definitions
are one type to an engine and to Binaryen, which keeps one entry under the name written first); each class keeps the names of its
own fields in the text. What follows:

- In the source they stay two types: one is not given where the other is needed.
- `typeId<A>()` and `typeId<B>()` are two numbers (since 2026-12-31; before, both were that of the first by name, and a program that
  told widgets or components apart by it mixed them). The number goes by the name in the source, `instanceof` by the object.
- A test at run time that would have to tell them apart is refused where it is written: `instanceof`, `as`, `is<C>(x)` (also
  inside a `catch`), when the static type of the value admits the other class: `unknown`, a base of both, an interface both
  implement. The message: `A and B have the same composition and are one type: they cannot be told apart at run time; add a
  field or use a tag field` (since 2026-12-31: `write @distinct class A, or use a tag field`; `@distinct` gives a class a type of its
  own, with no field more: [language.md](language.md), section 8). A test of a value whose type cannot hold the other class is as before.
- `class B extends A {}` with no field of its own is another type than `A`: it declares a supertype.

**Open or final: `@open`.** A class is final (`(sub final ..)`) unless its declaration says `@open class Base { .. }`; only an
open class is extended (`Base is not open: write @open class Base`). Nothing is found from the rest of the program any more
(before: final where no class of this program extended it and it was not `--shared`), so the type is the same in every module
that declares it. The same rule holds under `VObject`; `VObject` itself is open, and so is an `abstract` class (2026-12-31). A class of
another module's binary is as that module wrote it. `wtsc open <sources> [--write]` writes the mark before every class that
another extends.
Closed is the default because few classes are extended (59 of 888 in the first large program): a cast or a test of a
final type is one comparison, of an open one a walk of the supertypes.

**Across modules.** Two modules built one by one that declare the same classes under other names (a list node that refers to
itself; a ring of two declared in the other order) hand objects to each other through imports and exports with no `--wasm`, no
`--shared` and no cast, as built, after `wasm-opt -O2`, and merged by `wasm-merge` (one struct of each shape is left). A type
written by hand in WAT with the same composition is the same type. One side `@open` and the other not: `LinkError` at
instantiation, cleanly. In a `.d` file of declarations the classes of a signature are named as classes of our own files
(`import('./nb').Link`); `--wasm` is needed only for what is read from the binary: a `declare class` of a declared module (its
layout and names), and the check of a declared signature against it.

**Classes under `VObject` with methods: solved on 2026-12-31** ([language.md](language.md), section 7: a method says `@open`, and the
interfaces' places are out of the table). What it was: their table type has a slot for each method that some class of this program
overrides, and a class has a table type of its own only where that adds a slot. That is still found from the program, so two
modules agree on such a class only with `--shared` (every method a slot), as before. A rule by declaration is needed there too.

**Binaryen 132.** `-O2` (open world) keeps the groups and the types of the border; a single type that refers to itself is printed
without `rec`, which is the same type. No flag was needed. `--closed-world` rewrites types and is for a module that is whole
([language.md](language.md), section 22, "Smaller"; the `CLOSED` round of the tests). Size, fixtures `generics` and `ui`, module bytes before → after: raw 1673 → 1675 and 4744 → 4749, `-O2` 1134 → 1136
and 4112 → 4123; type section now 201 and 537 B raw (32 and 34 entries where one group was one entry).

## Not there

- A table or tag with `When<..>`. (Shared own memory and memory64 are there since 2026-12-30.)
- A function type of another module's binary as the type of a table. (Tables of classes and `exnref` values are there since 2026-12-31.)
- `e as exnref` in a closure of the catch: take it into a const first.
- Implicit tail calls: ~~never~~ of a function by itself alone (2026-12-31).
