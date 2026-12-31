# WebAssembly TypeScript (`.wts`): the language

The syntax of TypeScript, the machine of WebAssembly. `wtsc` translates sources to one Wasm GC module, as text (WAT).

**What the source says is what is in the Wasm.** A class is a struct type, a call is a `call`, a field is a `struct.get`. There is no
runtime, no hidden box, copy or conversion. What has no such plain form is refused, with `file:line:column` and what to write instead.

Version 0: nothing is fixed yet, and a release of it is an alpha. Every example here is compiled by `test/spec.test.mjs`: a comment `// f(1) → 2` is
what it gives when it runs, and in a list of refusals the comment is a part of what the compiler says. The module itself, for who links
modules or writes WAT beside them: [module.md](module.md).

1. [Sources and modules](#1-sources-and-modules) · 2. [Types](#2-types) · 3. [Numbers and conditions](#3-numbers-and-conditions) ·
4. [Statements](#4-statements) · 5. [Variables and constants](#5-variables-and-constants) · 6. [Classes](#6-classes) ·
7. [Overriding and interfaces](#7-overriding-and-interfaces-vobject-and-open) · 8. [When two classes are one type](#8-when-two-classes-are-one-type-distinct) ·
9. [null](#9-null) · 10. [Functions as values](#10-functions-as-values) · 11. [Generics](#11-generics) · 12. [Arrays](#12-arrays) ·
13. [Strings](#13-strings) · 14. [Exceptions and traps](#14-exceptions-and-traps) · 15. [Memories and views](#15-memories-and-views) ·
16. [Other modules](#16-other-modules) · 17. [async and await](#17-async-and-await) · 18. [Features and conditions of the build](#18-features-and-conditions-of-the-build) ·
19. [Built-in functions](#19-built-in-functions) · 20. [What is refused](#20-what-is-refused) · 21. [The standard library](#21-the-standard-library) ·
22. [The compiler and its tools](#22-the-compiler-and-its-tools) · 23. [Debugging](#23-debugging) · 24. [Limits](#24-limits)

Apart: [module.md](module.md) (several results, tail calls, tables, tags, data segments, the rules of the type section), [simd.md](simd.md),
[builtins.md](builtins.md) (atomics, `i31`, hints).

## 1. Sources and modules

- A source ends in `.wts` and is TypeScript, with the declarations in `lang/`. Two spellings are ours: `export @open class` and `@open` before a
  method, which TypeScript takes as decorators. `wtsc` checks it alone, as strict TypeScript would (section 22): what it reads and does not
  translate too.
- The files that are given and all that they import become **one module**. Files may import each other.
- The exports of the module are the exported functions of the files that are given (the entries); with `--export-all`, of every file.
- `import { a, b as c } from './list'`, `export`, `export { a } from './list'`; the end `.wts` is not written. There are no default
  exports, no `import * as`, no `export *`.
- `from 'std/list'` and other names without `./` are looked up in a table, never on the disk: `--import name=file.wts`, `--import
  name/=folder`. `std/` is known. A name that is not in the table is a module of the outside (section 16).
- At the top of a file stand classes, interfaces, functions, enums, `type`, `const`, `let`, imports and exports. No statement runs there.
- A comment is only a comment. A name starting with `$wts` is the compiler's.

## 2. Types

| Type | Wasm |
| --- | --- |
| `i32` `i64` `f32` `f64` `v128` | the value type |
| `bool` | an `i32`, 0 or 1 |
| `class C` | `(ref $C)`, a struct type: the fields of the bases, then its own |
| `T[]` | `(ref $arr)`, `(array (mut T))` |
| `interface I` | the object itself, `(ref $VObject)`: no wrapper |
| `(a: A) => R` | `(ref $bare)`: a reference to a function |
| `Closure<(a: A) => R>` | a struct: the function, then what it takes from around it |
| `T \| null` | the same reference, `(ref null ..)`. Of a number or `bool`: section 9 |
| `string`, `externref` | `externref`: a string of the host; any value of the host |
| `unknown` | `anyref`: any object, until `instanceof` or `as` says its class |
| `i31` | `(ref i31)`: 31 bits in a reference |
| `exnref` | `exnref`: what was caught (section 14) |
| `enum E` | nothing: a member is its `i32` |
| a view, `@view(16) class V` | an address: `i32`, or `i64` in a memory of 64 bits |
| `[A, B]` | several results of a function, and nothing else ([module.md](module.md)) |
| `i8` `u8` `i16` `u16` | how a field or a place of an array is kept; read as an `i32`, a write keeps the low bits. No type of a value |

`type Row<T> = T[];` is another name for a type and leaves nothing in the module.

There is no `number`, `any`, `undefined`, `object`, `bigint`, `symbol`, no union but `T | null`, and no type of an object written out.

## 3. Numbers and conditions

```ts
export function mix(n: i32, x: f64): f64 { return f64(n) * x + 1; }              // mix(2, 1.5) → 4
export function bits(a: i32): i32 { return (a << 4 | 0b11) & ~0x10 >>> 1; }      // bits(3) → 51
export function wide(a: i32): i32 { const w: i64 = i64(a) * 3_000_000_000; return i32(w >> 32); }   // wide(4) → 2
export function pick(a: i32, b: i32): i32 { return a > b && a != 0 ? a : b; }    // pick(2, 7) → 7
```

- `5` is an `i32` and `5.0` an `f64`, unless the place says another type: in `x + 1` with an `f64` the 1 is an `f64`. `0xffffffff` is taken for its bits.
- **No conversion is hidden.** `f64(x) f32(x) i32(x) i64(x)` are one instruction each. A float to a whole number is `trunc_sat`: it cuts,
  a value that is too large becomes the largest, `NaN` becomes 0.
- `+ - *` are for two numbers of one type, `/` too; `% & | ^ << >> >>> ~ ++ --` for `i32` and `i64`. `/`, `%` and `>>` are signed. `/` and `%` of
  whole numbers trap where the right side is 0. What is unsigned is a function: `divU(a, b)`, `ltU(a, b)` (section 19).
- A condition is a `bool`: a number is compared (`n != 0`), a reference is compared with `null`. `&&`, `||` and `? :` run the right side
  only when it is needed. `==` and `===` are the same.
- `x = v`, `x += v`, `x++` and `--x` may stand where a value is needed. What finds the place runs once.
- `Math.max min abs sqrt floor ceil trunc copysign` are one instruction, of `f64` or `f32`. Wasm has none for `Math.sin`.

## 4. Statements

```ts
export function count(n: i32): i32 {                   // count(10) → 15
  let s = 0;
  outer: for (let i = 0; i < n; i++) {
    switch (i % 4) {
      case 0: continue;
      case 1: { const twice = i * 2; s += twice; break; }
      case 3: if (i > 6) break outer;
      default: s++;
    }
  }
  return s;
}
```

`if`, `while`, `do`, `for`, `for .. of`, `break` and `continue` with or without a label, `switch`, `return`, `throw`, `try`.

- `switch` is for an `i32` with constant cases: a `br_table` where the cases are dense, else comparisons. A case runs on into the next. A
  variable of a case stands in braces.
- `for (const x of a)` goes over an array by an index, or over a class that declares `[Symbol.iterator]: ByIndex<T>` and has `length` and
  `at(i)`. No iterator is made.
- A statement is an assignment or a call. Several steps, `a, b`, stand only in the head of a `for`.
- A function that gives a value gives it on every way to its end.

## 5. Variables and constants

| Source | Wasm |
| --- | --- |
| `let`, `const` in a function | a local; its type is that of its value |
| `const N = 1 << 4;` at the top; `enum E { A, B = 5 }` | nothing: the number at each use |
| `let n: i32 = 0;` at the top | a mutable global |
| `const G: P = new P(3);` at the top | a global that is made with the module, by a constant expression |
| `const T: readonly f32[] = [0.5, 1.5];` at the top | an array filled from a data segment, once, before any export can be called |

- A variable at the top says its type, and starts as a constant: a number, a text, `null`, or an object or array of constants whose
  constructor only sets fields. What needs more is done in a function that the module calls when it starts:

```ts
class Table { sum: i32 = 0; }
let table: Table | null = null;
function boot(): Start { const t = new Table(); t.sum = 42; table = t; }
export function sum(): i32 { return table!.sum; }                                // sum() → 42
```

- A variable is read only after it has a value on every way that comes there. `var` and `using` are not there.

## 6. Classes

```ts
@open class Point {
  x: f64;
  readonly id: i32;
  tag: u8 = 7;
  static made: i32 = 0;
  constructor(x: f64, id: i32 = 1) { this.x = x; this.id = id; Point.made++; }
  get twice(): f64 { return this.x * 2.0; }
  moved(by: f64): Point { return new Point(this.x + by, this.id); }
}
class Named extends Point { name: string = "p"; }
export function run(): f64 {                                                     // run() → 13
  const p = new Point(1.5, 4).moved(2.5);
  const q: Point = new Named(3.0, 5);
  return p.twice + f64(q instanceof Named ? q.id : 0);
}
export function made(): i32 { return Point.made; }                               // made() → 3
```

| Source | Wasm |
| --- | --- |
| a field, a `readonly` field | a mutable field, an immutable one |
| `new C(a)` | `call $C.new`, which has the `struct.new` |
| `o.f`, `o.f = v` | `struct.get`, `struct.set` |
| `o.m(a)`, `C.s(a)`, `super.m(a)` | `call`, by name |
| `static n: i32 = 0`, `static readonly N = 4` | a global; the number at each use |
| `get x()`, `set x(v)` | methods, called where it says `o.x` and `o.x = v` |
| `x instanceof C`, `is<C[]>(x)`, `x as C` | `ref.test`, `ref.test`, `ref.cast` (traps); nothing towards a base |
| `private`, `protected` | nothing: who names the member is checked, also of a constructor |

- A plain class is exactly its fields. An object has no header of ours, no name and no table.
- A class is final unless it says `@open`, and only an open class is extended. The type then depends on the class alone, not on what
  else is in the program.
- Fields of `u8`, `i8`, `u16`, `i16` take one and two bytes.
- A field that is never null has its value when the object is made. Where the constructor uses `this` before all are set, those fields
  are tested at each read instead. Readonly fields are set before `this` is used.
- `[i: i32]: T` in a class lets `o[i]` be `o.at(i)`, and `o[i] = v` be `o.set(i, v)`.
- A parameter may have a constant that stands in for it: `f(a: i32 = 9)`. Parameters by name, `f({ b, c = 1 }: { b: i32; c?: i32 })`, are called
  `f({ b: 2 })`: a way to write the arguments, no object is made.

## 7. Overriding and interfaces: `VObject` and `@open`

A table of methods is asked for. A class that `extends VObject` has one hidden field, the reference to its table.

```ts
interface Sized { size(): f64; }
abstract class Shape extends VObject {
  abstract area(): f64;                                // a place of the table
  @open sides(): i32 { return 0; }                     // a place of the table, with a body
  label(): i32 { return this.sides() * 100; }          // no place: called by name
}
class Square extends Shape implements Sized {
  readonly w: f64;
  constructor(w: f64) { super(); this.w = w; }
  override area(): f64 { return this.w * this.w; }
  override sides(): i32 { return 4; }
  size(): f64 { return this.w; }
}
class Round extends Shape { override area(): f64 { return 3.0; } }
export function run(): f64 {                                                     // run() → 412
  const all: Shape[] = [new Square(3.0), new Round()];
  let sum = 0.0;
  for (const s of all) sum += s.area() + f64(s.label());
  return sum;
}
export function size(): f64 { const s: Sized = new Square(5.0); return s.size(); }   // size() → 5
```

| Call | Wasm |
| --- | --- |
| a method that says `@open` or `abstract` | `call_ref` through the table; `call` where nothing overrides it and no object comes from another module |
| any other method | `call`. To override it is refused |
| through an interface, one function answers | `call` |
| through an interface, several answer | from the table to the places of the interfaces, one cast, `call_ref` |

- `override` is written on every method that a base has too. An override takes and gives what the method above does; it may give `T`
  where that one gives `T | null`.
- An interface has methods and getters only. A class says that it implements one; to have the same methods is not enough.
- `super()` is written first in a constructor below `VObject`: TypeScript asks for it, nothing is called.
- `abstract` is for methods and getters. An abstract class is open and is never made.

## 8. When two classes are one type: `@distinct`

Wasm compares types by what they are made of. Two classes with the same fields in the same order and the same base are **one type**, in
one module and across modules, whatever they are called. So objects go between modules that are built one by one, with no agreement but the
class itself.

In a source they stay two types: one is not taken for the other. Only a test at run time cannot tell them apart, and is refused where it would
have to. A class that is to be told apart says so:

```ts
@distinct class Meters { v: f64 = 2.0; }
@distinct class Feet { v: f64 = 3.0; }
function kind(x: unknown): i32 { return x instanceof Meters ? 1 : x instanceof Feet ? 2 : 0; }
export function run(): i32 { return kind(new Meters()) * 10 + kind(new Feet()); }   // run() → 12
```

- `@distinct` makes the type one of its own by a second type that stands beside it, made from the name of the class. An object is no larger. It
  costs some bytes in the type section.
- Another module that declares the class with the same name, the same fields and `@distinct` has the same type. So has another file of this one.
- Every rule of the type section: [module.md](module.md), "Classes of the same composition are one type".

## 9. null

```ts
class Node { v: i32 = 1; next: Node | null = null; }
export function sum(): i32 {                                                     // sum() → 2
  const head = new Node();
  head.next = new Node();
  let s = 0;
  for (let n: Node | null = head; n !== null; n = n.next) s += n.v;
  return s;
}
export function second(): i32 { return new Node().next?.v ?? -1; }               // second() → -1
function half(n: i32): i32 | null { return n % 2 == 0 ? n / 2 : null; }
export function halves(): i32 { return (half(8) ?? 0) + (half(7) ?? 100); }      // halves() → 104
```

- `T` is `(ref $T)` and is never null; `T | null` is `(ref null $T)`. A field, a method or an index of a value that may be null is refused until
  it was tested. `string`, `externref` and `unknown` are nullable in Wasm.
- A test tells of a variable of the function, a parameter, and a way of `readonly` fields from one: `x !== null`, `!`, `&&`, `||`, an early `return`,
  `instanceof`. An assignment takes it back, or gives it: after `if (x === null) x = new C();` x is there. After an `if` holds what holds at the end of both sides. A field that is not `readonly` is taken into a `const` first.
- `x!` traps where x is null. `a ?? b` and `a?.f ?? b` are branches on null. `a?.f` alone would be `undefined`, which is not there; `a?.m();` as a
  statement is.
- `i32 | null` and `bool | null` are kept in an `i64`, `f64 | null` and `i64 | null` in a `v128`: two parts of one value, and no object. The host does not see such
  a type: it is refused where a function goes to or comes from another module.
- **Places that start empty.** A place of `new Array<T>(n)` holds nothing at first. Its type stays `T`; to read one that was never written traps.

## 10. Functions as values

| Written | In Wasm | What is made |
| --- | --- | --- |
| `(a: A) => R` | a reference to a function, `call_ref` | nothing. The function may take nothing from around it |
| `Closure<(a: A) => R>` | a struct with the function and what it takes | one object where such a function is written |
| `F extends (a: A) => R`, a type parameter | the generic function is copied for the function it is given, `call` | nothing |

```ts
function each<T, F extends (x: T) => void = (x: T) => void>(a: T[], f: F): void { for (const x of a) f(x); }
function twice(x: i32): i32 { return x * 2; }
function adder(by: i32): Closure<(x: i32) => i32> { return (x) => x + by; }
export function run(k: i32): i32 {                                               // run(10) → 66
  let s = 0;
  const some: i32[] = [1, 2, 3];
  each(some, (x: i32): void => { s += x * k; });       // no object
  const f: (x: i32) => i32 = twice;                    // no object
  return s + adder(4)(f(1));                           // one object
}
```

- A variable that a closure takes and that is assigned to stands in a cell, a struct of one field that both sides hold. The counter in the head
  of a `for` is not taken: write a `const` in the body.
- A function that is given for `F` is called, or handed to another such parameter. To keep it, use `Closure<..>`.
- A value of a bare type does not go where a `Closure<..>` is needed. Write `(a) => f(a)`.

## 11. Generics

One copy of a function or class for each list of types, translated for those types. Nothing is found out at run time.

```ts
class Box<T> {
  v: T;
  constructor(v: T) { this.v = v; }
  map<U>(f: Closure<(x: T) => U>): Box<U> { return new Box(f(this.v)); }
}
function first<T>(a: T[], otherwise: T): T { return a.length > 0 ? a[0] : otherwise; }
export function run(): f64 {                                                     // run() → 7.5
  const none: f64[] = [];
  const b = new Box(3).map((x) => f64(x) + 1.5);       // Box<i32>, map<f64>, Box<f64>
  return b.v + first(none, 3.0);
}
```

- **Finding the types.** They are found from the arguments, `f(x)` and `new Box(5)`, or from what the place asks for: `const b: Box<i64> = new
  Box(3)`. The first argument that says a type decides; a number written out is asked last and is an `i32` or an `f64`. Nothing is converted
  to make another fit. Where nothing says it, the types are written: `f<i32>(x)`.
- **Methods with type parameters** are functions that are given the object. They are called by name: not `@open`, not `abstract`, not
  overridden, not in an interface.
- `T extends number` (any number type), `T extends Shape`: a copy is made only for a type that is one. In a body, `isInteger<T>()`, `isFloat<T>()`, `isReference<T>()`,
  `isNullable<T>()` and `sizeof<T>()` are known for each copy, and the side of an `if` that does not hold is not translated.
- A class with type parameters has no static fields. An interface may have type parameters.
- A copy that asks for a next one without end is refused.

## 12. Arrays

| Source | Wasm |
| --- | --- |
| `new Array<T>(n)` | `array.new_default` |
| `[a, b, c]`, where a type says it is a `T[]` | `array.new_fixed` |
| `a[i]`, `a[i] = v`, `a.length` | `array.get`, `array.set` (trap outside), `array.len` |
| `array_copy(to, at, from, start, n)`, `array_fill(a, at, v, n)`, `array_clear(a, at, n)` | `array.copy`, `array.fill` |

The length is fixed: there is no `push`. A list that grows is `List<T>` of `std/list`. `u8[]`, `i8[]`, `u16[]`, `i16[]` are packed. An array of
numbers is one and the same type in every module. `B[]` is not taken for `A[]`, also where `B extends A`: a write would put an `A` in it.

## 13. Strings

A `string` is one of the host, and its operations are the JS string builtins of the engine (feature `jsString`, or `jsStringImports` where the page
gives them).

- `"text"` is an imported global whose name is the text. The host says `{ builtins: ['js-string'], importedStringConstants: '' }` when it compiles the module, and gives
  `new WebAssembly.Instance` an object of imports, `{}` where there is nothing else: Firefox and Safari ask for one, V8 does not.
- `"text"`, `a + b`, `===`, `<`, `s.length`, `s.charCodeAt(i)`, `s.substring(a, b)`, `String.fromCharCode(c)`, and
  `fromCharCodeArray(a, from, to)` and `intoCharCodeArray(s, a, at)` of a `u16[]`.
- The numbers of `substring` are read without a sign. JavaScriptCore reads them with one (Safari 27.4, Bun 1.5.0), so a negative number gives another text there: give none.
- `` `${n} of ${s}` `` takes strings and `i32`. How an `f64` is written is a choice, and no instruction makes it: write a function, or import one.

## 14. Exceptions and traps

```ts
class Full { at: i32; constructor(at: i32) { this.at = at; } }
let closed: i32 = 0;
function put(i: i32): void { if (i > 2) throw new Full(i); }
export function run(): i32 {                                                     // run() → 30
  try { for (let i = 0; ; i++) put(i); }
  catch (e) { if (e instanceof Full) return e.at * 10 + closed; throw e; }
  finally { closed++; }
}
```

- `throw o` is of an object of a class (feature `exceptions`, or `exceptionsLegacy` for older engines). `catch (e)` gets what this language
  threw, as `unknown`. What `return` gives is computed before the `finally`, which runs for everything that passes, also an exception of the host.
- A tag of one's own, `new Tag<[i32, f64]>()`, throws values and no object; `e as exnref` holds what was caught: [module.md](module.md), "Tags".
- **A trap is not caught.** These trap by themselves: a place outside an array or a memory, a whole number divided by 0, `x!` of null, `x as C` of
  another class, the end of the stack. `trap("text")` and `assert(condition, "text")` trap where it is said. The text is in no module: `--codes <file>`
  writes code, place and text as JSON, and with a reporter (`import { fail } from "wts"`) the module calls it with the code first.

## 15. Memories and views

```ts features=threads,memory64
const heap = new Memory(1, 4);                         // pages of 64 KiB: at first, at most
@view(16) class Mote { @at(0) x!: f32; @at(4) y!: f32; @at(8) kind!: i32; @at(12, "f32") heat!: f64; }
@view(16) class Motes { readonly [i: i32]: Mote; }
export function run(): f64 {                                                     // run() → 9.5
  const all = view<Motes>(1024);
  all[2].kind = 7;                                     // i32.store offset=8, at 1024 + 2 * 16
  all[2].heat = 2.5;
  return f64(load_i32(1024 + 32, 8)) + all[2].heat;
}
```

- `new Memory(..)`, `new SharedMemory(..)` (`threads`), `new Memory64(..)`, `new SharedMemory64(..)` (`memory64`) are memories of the module;
  one of another module is declared there. A second memory needs `multiMemory`, and is named last: `load_f32(p, 0, other)`.
- `load_i32(address, offset?, memory?)`, `store_i32(address, value, offset?, memory?)` and those of `i64 f32 f64 i8 u8 i16 u16` are one instruction.
  The offset is a constant.
- **A view** is a class over bytes: `@view(bytes)` says how far one row is from the next, `@at(offset)` where a field is, a second argument how it is kept.
  `view<V>(p)` and `addressOf(v)` make nothing. A view is a number: no `new`, `extends`, `null` or `instanceof`.
- **How many rows.** `const m = view<Motes>(p, n);` says it, for a `const` only. A build with `--debug-checks` then looks at each `m[i]`, also in a closure that takes `m`; section 23.
  Memory itself stops only at its end: without a count `m[n]` reads what lies behind. A view handed on to a function is an address again: say the count there.
  `m[4]` of 4 rows is an error in every build.
- **`@vectorize for (let i = a; i < n; i++) { y[i] += k * x[i]; }`** does as many rows a turn as 16 bytes hold, with `v128`: [module.md](module.md), "Loops with v128".
- **Memory of 64 bits.** An address of a `Memory64` is an `i64`, in every load, store and view. An `i32` there is refused; `i64(p)` is written.
- `memory_copy(to, from, length, toMemory?, fromMemory?)` also goes between a memory of 32 and one of 64 bits; the length is then an `i32`. Engines take it (V8: tried).
  Binaryen up to version 134 stops at the instruction (mended in its main branch on 2026-12-23, #9402, so in the release after 134). Until then such a
  module does not go through `wasm-opt`. The way around: a module of its own with nothing but that copy, made to a binary by another assembler. It imports
  both memories, and the main module imports its function.
- Data segments, passive, active and as arrays: [module.md](module.md).

## 16. Other modules

What another module gives is declared in a file `.d.wts`, as TypeScript declares a module it has no file of.

```ts files
// file: main.wts
import './host.d';
import { now, log as say, memory } from "host";
export function run(): i32 { say("hello"); return i32(now()) + load_i32(0); }
// file: host.d.wts
declare module "host" {
  export function now(): f64;
  export function log(text: string): void;
  export const memory: Memory;
}
```

- The import is `"host" "now"`. What is not used is not imported. One name may be declared with several lists of parameters.
- Numbers, `bool`, `string`, `externref`, `unknown`, arrays of numbers and classes go over the border, as they are. A class is named from a file
  that both modules have: `export function make(): import('./point').Point;`. Not: a class that implements an interface, a closure.
- An `i64` is a BigInt in JavaScript.
- A `declare function f(..)` in a source itself is imported from the module `"env"`.
- `wtsc bind x.wasm` writes the declarations of a Wasm module: its struct types as classes, its functions and globals. The build is then given
  `--wasm m=x.wasm`: the types are copied from the binary, and what is declared is held against it.
- `wtsc bind-rust` and `wtsc link-rust` let a kernel in Rust work on the objects of a module.

## 17. async and await

With the feature `jspi` the engine stops the whole stack. Nothing is added to the module: no state machine, no Promise.

```ts files features=jspi
// file: main.wts
import './host.d';
import { load } from "host";
export async function run(): Promise<i32> { return await load(3) + 1; }
// file: host.d.wts
declare module "host" { export function load(id: i32): Promise<i32>; }
```

JavaScript gives `new WebAssembly.Suspending(load)` and calls `WebAssembly.promising(exports.run)()`. `await` stands before the call itself; a Promise is
not held. While one call waits another may come in and change fields and variables of the top. Which functions these are the binary does not say: `--meta` (section 22) does.

## 18. Features and conditions of the build

What every engine with Wasm GC has is always there. The rest is named, `--features=a,b`, and a source that needs one without it is refused:

| Feature | For | Chrome / Firefox / Safari / Node |
| --- | --- | --- |
| (always) | GC, SIMD, tail calls, bulk memory, several results, atomics | 119 / 121 / 18.2 / 22 |
| `exceptions` | `throw`, `try`, tags | 137 / 131 / 18.4 / 24.15 |
| `exceptionsLegacy` | the same, in the older form | 95 / 100 / 15.2 / 17 |
| `jsString` | strings, as builtins of the engine | 130 / 134 / 26.2 / flag |
| `jsStringImports` | strings, from functions that the page gives | any |
| `multiMemory` | a second memory | 120 / 125 / none / 22 |
| `threads` | `SharedMemory` | 74 / 79 / 14.1 / 16.4 |
| `memory64` | `Memory64` | 133 / 134 / 27.3 / 24 |
| `relaxedSimd` | the relaxed calls of simd.md | 114 / 145 / 27.3 / 21 |
| `jspi` | `async`, `await` | 137 / 153 / 27 / 26 |

(The versions are from `features.json` of WebAssembly/website, 2026-12-30.) `wtsc binaryen-flags --features=..` prints what `wasm-opt` is told.

```ts define=TRACE=true
class Job {
  id: i32 = 3;
  lock: When<"feature.threads", i32> = 0;              // in the struct only with the feature
  seen: When<"define.TRACE", i32> = 0;                 // only with --define TRACE=true
}
export function run(): i32 {                                                     // run() → 4
  const j = new Job();
  if ($wts.feature.threads) j.lock = 1;
  if ($wts.define.TRACE) { j.seen = 1; return j.id + j.seen; }
  return j.id;
}
```

- `$wts.feature.x` and `$wts.define.NAME` (a bool, an `i32`, an `f64` or a text) are known when the module is made. The side of an `if`, `? :`, `&&`,
  `||` or `switch` that is not taken leaves nothing.
- `When<condition, T>` on a field, a variable of the top, a parameter, a result, a method or an imported memory: the thing is there only where the
  condition holds. `Unless<..>` is its mirror. Such a thing is used only where the condition was asked, and that is checked in every build.

## 19. Built-in functions

Each is one instruction or none. The declarations are `lang/gc.d.ts`, `lang/simd.d.ts` and `lang/atomic.d.ts`.

| | |
| --- | --- |
| Conversions | `f64 f32 i32 i64(x)`; of a whole number without a sign `f64U f32U i64U(x)`, to one `i32U i64U(x)`; the bits `f32Bits f32OfBits f64Bits f64OfBits(x)`; `extend8_s extend16_s extend32_s(x)` |
| Without a sign | `ltU leU gtU geU divU remU(a, b)` |
| Bits | `clz ctz popcnt(x)`, `rotl rotr(a, b)` |
| Memory | `load_*`, `store_*`, `memory_copy`, `memory_fill`, `memory_size`, `memory_grow`, `memory_init`, `data_drop`, `atomic.*` |
| Arrays | `array_copy`, `array_fill`, `array_clear` |
| Views | `view<V>(address)`, `addressOf(v)` |
| Types | `is<T>(x)`; `typeId<T>()`, a number of the type in this module, one for each class, also of two that are one Wasm type; `sizeof<T>()`, `isInteger<T>()`, `isFloat<T>()`, `isReference<T>()`, `isNullable<T>()` |
| Control | `trap`, `assert`, `likely(c)`, `unlikely(c)`, `return tailcall(f(x))`; a function that returns its own call (`return f(n - 1)` in `f`) does so without a stack by itself |
| Vectors | `v128.*`, `f32x4.*`, `i32x4.*` .. |
| The module | `Exported<T>`, `global_set`, `Table`, `table_*`, `ElemSegment`, `Tag`, `Start`, `DataSegment`, `data_at` |

## 20. What is refused

Because it has no plain form in Wasm: it would need a runtime, a hidden object or a hidden conversion. Each line is a source of its own.

```ts refused
export function f(x: number): void {}                                            // `number` is not in the subset: i32 or f64
export function f(a: i32, b: f64): f64 { return a + b; }                         // both sides are i32 or both f64
export function f(x: i32): i32 { if (x) return 1; return 0; }                    // a condition is a bool
export function f(a: any): void {}                                               // the type any is not in the subset
export function f(a: i32 | f64): void {}                                         // of the unions there is T | null
export function f(a: "x" | "y"): void {}                                         // An enum is: enum Side { Left, Right }
export function f(): void { const o = { a: 1 }; }                                // an object is made by new, of a class
export function f(a: i32[]): i32[] { return [...a]; }                            // would make an array that is not seen
export function f(...a: i32[]): i32 { return 1; }                                // Take the array: a: i32[]
export function f(x: string | null): i32 { return x?.length; }                   // the subset has no undefined
export function f(x: f64): string { return `${x}`; }                             // Write a function for it
export function f(x: f64): f64 { return Math.sin(x); }                           // Wasm has no instruction
export function f(a: f64, b: f64): f64 { return a % b; }                         // % is for i32 and i64
export function f(): void { var a = 1; }                                         // `var` is not in the subset
function* f(): i32 { yield 1; }                                                  // function* and yield are not in the subset
interface P { x: f64 }                                                           // an interface has methods only
class A { #x: i32 = 0; }                                                         // Write private x
class A { constructor(private x: i32) {} }                                       // x: T; constructor(x: T) { this.x = x; }
abstract class A extends VObject { abstract n: i32; }                            // abstract get n(): i32
class A {} class B extends A {}                                                  // write @open class A
class A { x: i32 = 0; } export function f(a: A | null): i32 { return a.x; }      // test it first
class A { v: i32 = 0; } class B { v: i32 = 0; } export function f(u: unknown): bool { return u instanceof A; }   // write @distinct class A
function g(): i32 { return 1; } let a: i32 = g();                                // a constant is made of numbers
```

Also not there: `**`, `&&=`, `||=`, `??=`, `typeof`, `in`, `delete`, `for .. in`, a unary `+`, `5n` (write `const a: i64 = 5`), namespaces, a function declared inside a
function, regular expressions, and the library of JavaScript (`Map`, `console`, `a.push`).

What is wrong in the bodies of functions is told all at once, 20 at most; what is wrong in a declaration is told alone, for nothing after it can be trusted.

## 21. The standard library

Sources in the language itself, `lang/std`. What is not imported is not there.

| | |
| --- | --- |
| `std/list` | `List<T>`: `l[i]`, `length`, `push`, `pop`, `removeAt`, `truncate`, `clear`, `reserve`, `for of` |
| `std/int_map`, `std/str_map`, `std/obj_map` | `IntMap<V>`, `StrMap<V>`, `ObjMap<K, V>`: `get(key, otherwise)`, `set`, `has`, `remove`, and `next(from)` with `keyAt` and `valueAt` to go over them |
| `std/bit_set` | `BitSet` |
| `std/memory` | views of rows of numbers: `Floats`, `Ints`, `Bytes`, `Vec3f`, `Mat4f` .. |

```ts
import { List } from 'std/list';
import { IntMap } from 'std/int_map';
export function run(): i32 {                                                     // run() → 45
  const l = new List<i32>(), m = new IntMap<i32>();
  for (let i = 0; i < 5; i++) l.push(i);
  for (const x of l) m.set(x, x * 10);
  return m.get(4, 0) + l.length + m.get(9, 0);
}
```

## 22. The compiler and its tools

```
wtsc <a.wts> -o a.wat                                check and translate
wtsc build <a.wts> -o a.wat                          the same
wasm-opt a.wat $(wtsc binaryen-flags) -O2 -o a.wasm  the binary: Binaryen
wtsc opt a.wat --preset dev -o a.wasm                the same through the cache: features and -O1, or --preset release
```

`wtsc --help` lists every command and option; `wtsc --version` says which compiler it is.

### Smaller

`-O2` alone leaves much of a WasmGC module as it is: the optimiser has to think that others read the objects. For a module that is **whole** (no other module and no
page reads the fields of its objects; an object may still go out and come back as `unknown`) say so, and let it follow the types:

```
wasm-opt a.wat $(wtsc binaryen-flags) --closed-world --type-unfinalizing -O2 --type-ssa --gufa -O2 --type-merging -O2 --type-finalizing --reorder-types -o a.wasm
```

| A game of 126 files, Binaryen 132 | Bytes | gzip | Time |
|---|---|---|---|
| `-O2` | 340,021 | 142,295 | 1.0 s |
| `-O3 -O3` | 356,007 | 146,407 | 3.2 s |
| the line above | 290,831 | 126,209 | 3.5 s |
| the same with `-Os` | 287,542 | 125,793 | 4.1 s |
| and with `--string-lifting` | 287,498 | 125,835 | 4.9 s |

- The time of a frame of three games did not change beyond the noise of the measurement. What is won is the download.
- In the types of that game: 3,778 → 2,227 fields, 1,207 → 1,108 types, 483 → 315 casts, 299 → 146 calls through a table (`-O3` against the line above). A field that is
  written and never read is gone, and so is a class that nothing makes.
- What the source can say to the optimiser: `@inline`, `@noinline`, `@removable`, `@idempotent` ([module.md](module.md), "What a function says to the optimiser").
- What was tried beside it and gives less than 1 % ([cookbook](https://github.com/WebAssembly/binaryen/wiki/Optimizer-Cookbook)): `--generate-global-effects` before each `-O2` (0.5 % of gzip, 2 s more), `--converge`
  (0.2 %, twice the time), `--monomorphize` and `--reorder-functions` (smaller, larger after gzip). `--rereloop` and `-O4` stop: they do not know
  `try_table`, `throw` and `br_on_null`. On the 6,200 functions of the game without those `--flatten --rereloop` makes gzip 1.4 % larger: the control flow is in shape already.
- **Not for a module that shares classes with another** (section 17): `--closed-world` may change their fields, and the two no longer have one type.
- `--traps-never-happen` is not in the line: a trap of the source (an index out of bounds, `x!` of null, a cast) is part of what it means.
- Strings: Binaryen can read the calls of `wasm:js-string` as operations of its own (`--string-lifting --pass-arg=string-constants-module@` before, `--string-lowering-magic-imports-assert`
  and one more `-O2` after) and join constants at build time. It is worth it only where a program joins many constant texts. Its `stringref` type is inside Binaryen alone: no browser sees it.
- What the guides of Binaryen ask of a compiler ([lowering](https://github.com/WebAssembly/binaryen/wiki/GC-Implementation---Lowering-Tips), [optimizing](https://github.com/WebAssembly/binaryen/wiki/GC-Optimization-Guidebook)) is what
  `wtsc` writes: a table of methods is an immutable global with immutable fields, the field of an object that holds it is immutable and of the most exact type, a class is a type,
  `readonly` is immutable, what is never null is a type without null. What has to run when the module starts stands in one function under `(start ..)`.

### The rest

- **The check.** The compiler refuses what it cannot translate, and what strict TypeScript would refuse: null flow (section 9), members and who may
  name them (`private`, `protected`), a variable read or a field left before it has a value, missing returns, types, `readonly`, what a type
  parameter extends, members of two enums compared (an enum is an `i32`, so what enum a value is of is read off the text). It also reads what the build does not translate, and throws away what that reading makes: the body of a generic, in a copy of
  its own where each type parameter is what it extends (`unknown` where it extends nothing; none where it extends `number`), and the side of a
  condition of the build that is not taken, with that feature or bool of `--define` the other way, one at a time. TypeScript itself is not run.
  These readings run side by side, each in a thread of its own with the files parsed anew from the texts the build read, and they start
  with the build itself, from what the texts show they will be (`$wts.feature.x`, `When<..>`, a generic); what they find is told in the
  order of one after another, so what is said is the same with any number of threads (env `WTSC_THREADS`, the cores of the machine; `1`:
  all in one, one after another).
- **All that is wrong, at once.** A refusal a line, what is met first first: what is read off the text before anything is translated (null given, a field
  left without a value, members of two enums), then each variable at the top, function, method and constructor, and each statement in one; then what the
  readings of the generics and of the sides not taken find, each place once. A statement that is refused is passed over, and a later one that reads what it
  declared or assigned is not refused for that again; nor is the translation of a declaration in which something was found before. A declaration that is
  refused (a class whose base is no class, a field or parameter of a type that is not in the subset, a member that is not one) is told, and the build goes on
  without it: what names it later (the function, the class, the member, `new C(..)`, `o[i]` of a class whose index is refused, a class below one whose base
  is refused) is not refused for that again. So is what is wrong with how the classes go together: a field that a base has already, an override that
  does not say so or overrides nothing, one of other types, a class that does not have what its interface or its abstract base asks for (it is then
  read as one that does not implement that interface, and what makes one is not refused again), a member less public than above. The classes are linked as
  if each were written as it has to be. What still stops the build: a class or interface that extends itself, an import or a name that is not
  found, the copies of a generic that have no end, what is wrong with the enums and constants, with the memories, the classes shared with another
  module and the binaries of `--wasm`. At most 20 are told, and how many more there are. The language server is told the same lines.
- **The cache of builds.** `wtsc build` keeps what it makes in `.wts-cache/`, in the folder of the first file given, and the same build again is read back
  from there: the same module to the byte, without parsing a file. It is found by the compiler itself, the arguments, the binaries of `--wasm`, and the texts of
  every file the build read, the standard library's too; for those it keeps the graph of the last build, each file with the hash of its text and what it
  imports, so that a file that changed is seen by reading the files and hashing them. A file that changed, or one it imports, is a build anew (a file's meaning is
  its text and what it imports, section 1); a build of texts as they were before is found again. A build that fails is not kept, nor one of an editor's unsaved
  texts. Env `WTSC_CACHE=<folder>` puts it elsewhere and `WTSC_CACHE=off` turns it off; `WTSC_CACHE_SIZE` (`1G`) is what it may hold, and the builds used
  longest ago go first; `wtsc cache clean [folder]` takes it away; `WTSC_CACHE_LOG=1` says on stderr whether a build was found, and which file changed if not.
  `wtsc files --graph` prints the graph.

  | 37,352 lines in 151 files (cloud, 4 cores) | Time |
  |---|---|
  | without the cache | 0.15 s |
  | the first build, kept | 0.16 s |
  | the same again | 0.014 s |
  | one file changed | 0.17 s: the whole build, as without it |

  A build that is not found reads and parses its files once for all its readings (the build's, and those of what it does not translate);
  the reading for the check of generics is left out where the files have no generic that is not a method.
- **`wtsc opt`: wasm-opt through the cache.** `wtsc opt a.wat [flags of wasm-opt] -o a.wasm` runs Binaryen's `wasm-opt` (`--wasm-opt=<path>`, env
  `WASM_OPT`, or the PATH) and keeps what it wrote, under `.wts-cache/v1/opt/` of the folder of the module given (the same `WTSC_CACHE`, `WTSC_CACHE_SIZE`,
  `WTSC_CACHE_LOG` and `cache clean`). The same module with the same flags, in the same order, to the same `wasm-opt` (what `--version` says, and the size of
  its file) is read back: the module and the source map of `-osm` to the byte, and what it said on stdout and stderr. Where the files are and what they are
  called is not in the key, nor is the compiler: a change of `wtsc` that writes the same text finds the run again. A source map given with `-ism` is read and is
  in the key. A flag that reads or writes a file of its own (`--symbolmap=file`, `--emit-*-wrapper`, `--initial-fuzz`, a list `@@file` of a pass), or arguments
  that are not understood (a second module: most likely the value of an option it does not know), are run as they are and kept nowhere.

  `--preset dev` puts the features of the build first (`wtsc binaryen-flags`, from `--features` and env `WTSC_FEATURES`) and `-O1`: little work, the binary
  soon. `--preset release` puts the features and the line for a module that is whole (above, "Smaller"); flags after it run after it.
  `wtsc binaryen-flags --preset dev|release` prints the same, for a `wasm-opt` of one's own.

  | The 37,352 lines above, a text of 5.2 MB, Binaryen 134 | First | Again |
  |---|---|---|
  | `--preset dev` | 0.43 s | 0.025 s |
  | `--preset release` | 0.50 s | 0.024 s |
  | no passes (`wasm-opt` alone, for the scale) | 0.23 s | |

  The tests keep their runs of `wasm-opt` the same way and under the same key (`test/helpers.mjs`, in `.wts-cache/` of the checkout, or `WTSC_CACHE`; `off`
  for none): of the 336 runs of `npm test`, a second `npm test` makes 38 again, those of `-g`, whose text names the folder of that run, and those of `link-rust`.
  `node test/tools/determinism.mjs` builds each example and fixture and a program of 40 files twice, and makes each to a binary twice in both presets
  (once on all cores, once on one), without the cache and through it, and holds them all against each other byte for byte; the CI runs it.
- **A build by modules** (`wtsc build --modules main.wts -o out/`). Each folder of the program is a module of its own: it is translated by
  itself, kept in the cache by itself, and imports what it uses of the others. Folders that import each other, around, are one module; the
  standard library is one too. `-o out/` (a folder) writes each module as a binary and `modules.json`, the order to load them in: each is
  instantiated with the exports of those before it under their names (`wts:lib`); what the program exports are the exports whose names have
  no `#`. `-o a.wasm` (or `a.wat`) joins them with Binaryen's `wasm-merge` (env `WASM_MERGE`; `wasm-as` and `wasm-dis` beside it) into one
  module, which answers as the program built whole does. That is for the time of writing it: what is shipped is built whole, as before, and is
  the same to the byte.

  A function, a method, a constructor, a table of methods or a variable of another module's file is imported from that module, by a name that
  both builds give it alike: the file under the folder of the program, `#`, the name in the source (`lib/list.wts#List.push`). A copy of a
  generic is written by each module that uses it. A module of another file reads that file as any build does, for its types; for the cache it
  counts only what it uses there: the file without the bodies of the functions and methods that are no generic and say what they give. So a
  change inside such a body builds that module again and no other; a change of what another module sees of it (a signature, a field, a
  constructor, a generic, a constant) builds those that import it too. What one module throws another catches (the tag is in a module of
  what all share, `wts:rt`); an open method is called through the table, as an object may come from another module.

  An interface has a table of its own in a build by modules, `$I.it`, a struct with a place for each of its methods. It is the same type in
  every module, and no other interface's: a mark made from its file and its name stands beside it, as for `@distinct`. The table of a class
  holds in `$it` the table of the one interface it implements, or those of all of them, and a call through an interface looks for its table
  there (a test of the type of each, most often one). So a class of one module implements an interface of another, and either calls through
  it. Where the program is built whole nothing of this changes: one struct for all the interfaces, and `call` where one function answers.
  `typeId<C>()` of a class is a number made from its file and its name, the same in every module (and not its place in `--names`).

  | 37,352 lines in 11 folders (cloud, 4 cores, median of 5) | Time |
  |---|---|
  | built whole, without the cache | 0.16 s |
  | built whole, one body changed | 0.18 s |
  | by modules to a folder, one body changed | 0.08 s |
  | by modules to a folder, nothing changed | 0.08 s |
  | by modules joined, one body changed | 0.24 s (wasm-merge alone: 0.12 s) |
  | by modules to a folder, a signature changed | 0.24 s: the module and those that import it |

  With `--export-all` every function that a module writes is an export of the program, by the name that a build of the whole program gives
  it: each module offers what it writes under a name with `#`, and when all are known each is given its name (one that two files have: the
  second with the mark of its file, `make@list`; a copy of a generic, written by several modules, once). So `-o out/` and `-o a.wasm` export
  the same as `wtsc build --export-all`.

  `--preset dev` puts each module through `wasm-opt` by itself (the features and `-O1`) before it is written or joined, and through the cache
  of `wtsc opt`: a module that did not change is read back from `.wts-cache/v1/opt/` and not optimised again. `--preset release` is for a
  module that is whole: the modules are joined, and the program goes through `wasm-opt` with the line of a release (and the same cache); with
  `-o out/` it is refused. `--wasm-opt=<path>`, env `WASM_OPT`, or the one beside `wasm-merge`.

  | The same program, `--preset dev`, one body changed (cloud, 4 cores, median of 5) | Time |
  |---|---|
  | built whole, then `wtsc opt --preset dev` | 0.62 s (`wasm-opt` sees a new module) |
  | by modules joined | 0.25 s (one module optimised again) |
  | by modules to a folder | 0.16 s (nothing changed: 0.08 s) |
- **`--meta a.json`: what the one who loads the module has to know and the binary does not say.** The module is the same with it or without.

  ```json
  { "version": 1,
    "features": ["jspi"],
    "strings": null,
    "imports": [
      { "module": "host", "name": "load", "kind": "function", "params": [{ "name": "id", "type": "i32", "wasm": "i32" }], "result": { "type": "i32", "wasm": "i32" }, "async": true }
    ],
    "exports": [
      { "name": "run", "kind": "function", "params": [{ "name": "id", "type": "i32", "wasm": "i32", "default": 3 }], "result": { "type": "bool", "wasm": "i32" }, "async": true }
    ] }
  ```

  - `async`: an import with it is given as `new WebAssembly.Suspending(f)`, an export with it is called through `WebAssembly.promising`.
  - `type` is the type of the source, `wasm` that of the binary: a `bool` comes out as 0 or 1, an enum is an `i32`, a class is an object that JavaScript only holds.
  - `default`: the callers in the module write it. JavaScript that leaves the argument out gives 0, or null. An `i64`, NaN and Infinity are texts here.
  - `features`: those that the build names. `strings`: null, or how the texts come: the builtins to ask for (`{ builtins: ["js-string"],
    importedStringConstants: "" }`), and in `functions` those that a page gives itself where the engine has no builtins.
  - A memory has `address` (`i64` for a `Memory64`), `shared`, and for one of ours `initial` and `maximum`; a global `mutable`; a table `of`, `initial`, `maximum`; a tag `params`.
  - All imports of the source are there. `wasm-opt` takes out of the binary those that nothing calls; giving one too many does no harm. With `--export-all` methods
    are exported as well, and are not listed.

  `test/meta.test.mjs` has a loader of ten lines that knows nothing but this file.
- **Marks written by the compiler**: `wtsc open`, `vobject`, `closures`, `nulls`, each with `--write`, for sources that come from another language.
- **`wtsc lsp`**, a language server on stdin and stdout: errors as one types, hover, go to definition, references,
  completion, the outline of a file. References are those in the open files and what they import, and there is no rename for that reason.
  The server keeps one process of the compiler, `wtsc lsp-worker`, which builds a file as `wtsc` does, says what that build would print, and
  gives the hints of the file with the same build: a hover or a definition after a change is answered at once (a program of 37,352 lines:
  0.18–0.25 s before, now under 1 ms), and the types are kept of the file that is asked about alone (completion 0.16 s → 0.14 s). Where the
  worker stops, that run is a process of its own as before. A client for VS Code:
  `editors/vscode`, which has the server of the browser (below) in it for a machine without `wtsc`. `wtsc hints <a.wts>` prints the same facts as JSON.
- **The language server of the browser**, `compiler-wasm/`: the same server (`compiler/src/lsp_core.rs`) and the same builds
  (`worker.rs`) in a Wasm module of 3.5 MB (0.7 MB with brotli), for VS Code for the Web, github.dev or an editor on a page. It has no disk: the
  one who holds it gives it the files (`server.mjs`, `file(path, text)`; std is in the module, at `/std`), and a file that a build looked for and
  was not given is asked for (`missing()`). Messages of the editor go in as JSON and those to send come out; a run that waits for the moment
  after the last key is made by `tick()`. A fault of the compiler stops the instance, which the one who holds it makes again.
  `test/wasm_lsp.test.mjs` holds a conversation with it and with `wtsc lsp` and finds each message the same. A program of 10,000 lines, in
  Node: the file opened 0.33 s, a change 0.13–0.16 s, a hover after it under 1 ms (37,000 lines: 0.75 s, 0.45–0.5 s).
  `editors/vscode` runs it as the extension of VS Code for the Web (`web.js`, `node pack-web.mjs`), in a web worker, with the files of the
  workspace read by VS Code. CI runs that extension in VS Code for the Web itself (`@vscode/test-web`, Chromium) on `test/fixtures/vscode-web`.
  After a fault of the compiler the worker starts the server again, with the files and the open documents as they are.
- **The playground**, `playground/`: a page with Monaco and the same module, the files `main.wts`, `math.wts`, `host.d.wts`. What is wrong is
  shown as one types, with hover, definition, references, completion and the outline; Run builds `main.wts` in the page (`wtsc_compile`, then
  the binary of the WAT by the `wat` crate, with no pass of wasm-opt), runs `main()` and shows what `print` wrote, and the WAT. Serve the root
  of the repository (`python3 -m http.server`) and open `/playground/`. `node test/tools/playground.mjs firefox` (or `chrome`) opens it in a
  browser without a window and tries all of that; CI does, in both.

## 23. Debugging

`-g` marks each statement with its place, and `wasm-opt -g -osm a.map -osu a.map` makes the source map and keeps the names. A debugger then stops at lines of the source and
shows variables and fields by their names. A variable that a closure takes and assigns to shows as its cell. After `-O2` most variables are gone.

**`wtsc build --debug-checks`** looks at the index of a view whose count was said (`view<Motes>(p, n)`, section 15). Outside, the module traps as with `trap(..)`: the reporter is called if there is one,
`--codes` has the place, and two globals that the module exports say what it was: `exports['wts.index'].value` and `exports['wts.count'].value`. Without the option the module is the one without
the count. An array needs none of it: Wasm looks at each index in every build, and `-g` gives the line.

What only a debugger reads can be cut off and kept apart:

```
wtsc split-debug a.wasm -o a.small.wasm --debug a.debug.wasm
wtsc join-debug a.small.wasm a.debug.wasm -o a.wasm
```

The small module is what is shipped (a game after `-O2`: 99,252 bytes, and 36,024 apart). The other file holds the names and the address of the source map, and is a module of these sections alone. No place in the code moves, so
the source map and the stack of an error that comes from the small module fit both. A page joins them by itself: `new Blob([small, debug.slice(8)])`.

**What is in the module, and what is large.** Binaryen's tools read it; build with `-g`, or `join-debug` first, so that the names are there (`$F` is `$(wtsc binaryen-flags)`):

| Command | Gives |
|---|---|
| `wasm-opt a.wasm $F --symbolmap=a.sym` | `number:name` of each function, a line each: for the stack of an error of a module without names |
| `wasm-opt a.wasm $F --nm` | each function with its size in nodes; sorted, the largest first: `\| sort -t: -k2 -nr` |
| `wasm-opt a.wasm $F --metrics -O2 --metrics` | how many instructions of each kind (`StructNew`, `CallRef`, `RefCast`), and what the passes between changed |
| `wasm-opt a.wasm $F --func-metrics` | the same for each function |
| `wasm-opt a.wasm $F --print-boundary` | the imports and exports as JSON, with their Wasm types. `wtsc --meta` says more: the types of the source, defaults, what waits |
| `wasm-opt a.wasm $F --extract-function=name` | that function alone, to look at |
| `wasm-opt a.wasm $F -ism a.map -osm b.map -O2 -o b.wasm` | another round that keeps the source map right |
| `wasm-metadce a.wasm $F --graph-file=page.json -o b.wasm` | the module without the exports that the page does not use, and all that only they reach: functions, globals, classes; also where the page and the module hold each other in a circle. The names of the exports are in what `--meta` writes |
| `wasm-reduce` | the smallest module that still shows a fault |

## 24. Limits

- A module is translated whole each time that one of its files changed (0.17 s for 37,000 lines; section 22, "The cache of builds"); a build by modules
  translates the folder that changed. No cache for a file is there, and the language is kept fit for one: **what a file means is settled by it and by what it imports**, never by the rest of the program. That is why `@open`,
  `@distinct` and `Closure<..>` are written and not found. A new rule of the language has to keep to it.
- The optimiser may take traps away where it is told `--traps-never-happen`.
- `bind-rust` and `link-rust` are tied to one version of rustc and are the least settled part.
- An interface is of one module, but in a build by modules (section 22). A table of objects is not shared between modules.
- The tests pass in Node 26 and Chrome 159 (V8) and in Firefox 162 (SpiderMonkey) on Windows, and in Node 26 and Safari 27.4 (JavaScriptCore) on macOS 27.4, 2026-12-31; those of the editor's server and of the debugger are for Node alone.
  `node test/tools/browser.mjs <chrome | firefox | safari>` runs them in a browser.
- In Bun 1.5.0 (JavaScriptCore) they pass too, those of `memory64` with `BUN_JSC_useWasmMemory64=1`: it is off there. The stack of a trap has no places in the module, so a source
  map finds no line from it. Safari 27.4 has `memory64` on. Older versions of the browsers were not tried.
