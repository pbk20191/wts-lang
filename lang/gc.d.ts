// What a source may name besides its own classes and functions.
type i32 = number;
type f64 = number;
type bool = boolean;
/** An i32 as an f64 (f64.convert_i32_s). */
declare function f64(x: i32): f64;
/** An f64 as an i32, cut towards zero (i32.trunc_sat_f64_s). */
declare function i32(x: f64): i32;
type i64 = number; type f32 = number;
declare function i64(x: number): i64; declare function f32(x: number): f32;
/** A value of the host (JS): held and handed on, nothing more. */
interface Extern { readonly __extern: unique symbol }
type externref = Extern | null;
/** What was thrown, with its tag and values (exnref of Wasm, feature exceptions): `e as exnref` in a catch by tags, kept, and thrown again as it was: `throw x`. JavaScript cannot be given one. */
interface ExnReference { readonly __exn: unique symbol }
type exnref = ExnReference | null;
/** Only as what an array holds (`u8[]`): kept in 1 or 2 bytes, read as an i32. */
type i8 = number; type u8 = number; type i16 = number; type u16 = number;
/**
 * A memory of another module is an export of a declared module, in a file of declarations (host.d.wts):
 *   declare module "env" { export const memory: Memory; }
 * and is imported under that name, after the file itself: import './host.d'; import { memory } from "env";
 * A load and a store are one instruction each (f32.load ..). [offset]: a number written out, the instruction's own offset, which does
 * not wrap; [memory]: which, where the module declares several.
 * And a function of another module, the same way: declare module "ffi" { export function wk_step(dt: f64): i32; }, and
 * import { wk_step as step } from "ffi". The name of the module and of the export are the two names of the Wasm import.
 */
interface Memory { readonly __memory: unique symbol }
/** A memory that threads share (`export const memory: SharedMemory;`): the import says `shared`. With the feature threads only. */
interface SharedMemory extends Memory { readonly __shared: unique symbol }
/**
 * A memory whose addresses are of 64 bits, with the feature memory64 only. Every address in it is an i64, and so are the length of a
 * memory_fill and of a memory_copy within such memories, and what memory_size and memory_grow give and take. The declarations below
 * say i32 for all memories; the compiler holds each call against the memory that it names.
 */
interface Memory64 extends Memory { readonly __wide: unique symbol }
interface SharedMemory64 extends Memory64 { readonly __shared: unique symbol }
declare function load_i32(address: i32, offset?: i32 | Memory, memory?: Memory): i32;
declare function load_i64(address: i32, offset?: i32 | Memory, memory?: Memory): i64;
declare function load_f32(address: i32, offset?: i32 | Memory, memory?: Memory): f32;
declare function load_f64(address: i32, offset?: i32 | Memory, memory?: Memory): f64;
declare function load_i8(address: i32, offset?: i32 | Memory, memory?: Memory): i32;
declare function load_u8(address: i32, offset?: i32 | Memory, memory?: Memory): i32;
declare function load_i16(address: i32, offset?: i32 | Memory, memory?: Memory): i32;
declare function load_u16(address: i32, offset?: i32 | Memory, memory?: Memory): i32;
declare function store_i32(address: i32, value: i32, offset?: i32 | Memory, memory?: Memory): void;
declare function store_i64(address: i32, value: i64, offset?: i32 | Memory, memory?: Memory): void;
declare function store_f32(address: i32, value: f32, offset?: i32 | Memory, memory?: Memory): void;
declare function store_f64(address: i32, value: f64, offset?: i32 | Memory, memory?: Memory): void;
declare function store_i8(address: i32, value: i32, offset?: i32 | Memory, memory?: Memory): void;
declare function store_u8(address: i32, value: i32, offset?: i32 | Memory, memory?: Memory): void;
declare function store_i16(address: i32, value: i32, offset?: i32 | Memory, memory?: Memory): void;
declare function store_u16(address: i32, value: i32, offset?: i32 | Memory, memory?: Memory): void;
/** memory.copy and memory.fill: [length] bytes. With several memories the last arguments say which: of a copy to, then from. */
declare function memory_copy(to: i32, from: i32, length: i32, toMemory?: Memory, fromMemory?: Memory): void;
declare function memory_fill(at: i32, byte: i32, length: i32, memory?: Memory): void;
/**
 * Numbers that the module carries as bytes (a passive data segment), the low byte first: `const S: DataSegment<f32> = [0.5, 1.5];`
 * at the top of a file. No array and no variable: it is named in memory_init and data_drop only. Nothing is written into a memory
 * when the module is made.
 */
type DataSegment<T> = readonly T[];
/** memory.init: the bytes [from, from + length) of the segment to the address [to]. Traps past the end of either, and after data_drop. */
declare function memory_init(segment: DataSegment<number | bigint>, to: i32, from: i32, length: i32, memory?: Memory): void;
/** data.drop: the bytes of the segment are given back; a memory_init of it with a length traps from then on. */
declare function data_drop(segment: DataSegment<number | bigint>): void;
/**
 * A view is an address with a type: a class with @view(bytes) before it, whose fields say where they are, @at(offset) x!: f64.
 * Reading a field is a load, setting it a store; there is no object, and `new` is refused. v[i], where the class has
 * readonly [i: i32]: V, is i times the bytes of a V further. These two change the name only: the i32 is the same.
 */
/**
 * The two decorators: @view(16) class Mote { @at(4) x!: i32; @at(8, "f32") y!: f64 }. An index (`[i: i32]: V`) has no place of its
 * own, it is the rows from the address on; how they are kept, where that is not their type, is said with the class: @view(4, "f32")
 * class Floats { [i: i32]: f64 }. They do nothing when they run: the compiler reads them. No comment says anything to the compiler.
 */
declare function view(bytes: i32, memory?: Memory | string, kept?: string): (target: unknown, context: unknown) => void;
declare function at(offset: i32, kept?: string): (target: unknown, context: unknown) => void;
/** `@open class Base { @open m(): i32 { .. } }`: a class that others may extend, a method that those may override. A class without it
 * is final: its Wasm type is `(sub final ..)`. A method without it is called by name; with it, it is a place of the table of methods. */
declare function open(target: unknown, context: unknown): void;
/** `@distinct class Text { .. }`: a type of its own, also beside a class with the same fields and base. Without it the two are one Wasm
 * type, and `instanceof`, `as` and `is` that would tell them apart are refused. The name counts, here and in other modules; an object is
 * not larger. */
declare function distinct(target: unknown, context: unknown): void;
/** [count]: how many rows it has, where a const holds the view: const m = view<Motes>(p, n). With --debug-checks an index outside stops
 * the module; without, nothing of it is in the module. */
declare function view<V>(address: i32, count?: i32): V;
declare function addressOf(view: object): i32;
/** array.copy (the two may be one array) and array.fill: [count] places. Outside an array they trap. */
declare function array_copy<T>(to: T[], at: i32, from: readonly T[], start: i32, count: i32): void;
declare function array_fill<T>(a: T[], at: i32, value: T, count: i32): void;
/** The places as a new array has them: 0, or empty. A place of an array whose type says never null traps when it is read empty. */
declare function array_clear<T>(a: T[], at: i32, count: i32): void;
/** Of whole numbers read as unsigned: one instruction each (i32.lt_u, i64.div_u ..). `>>>` is shr_u. Both sides are i32, or both i64. */
declare function ltU(a: number, b: number): bool; declare function leU(a: number, b: number): bool;
declare function gtU(a: number, b: number): bool; declare function geU(a: number, b: number): bool;
declare function divU(a: number, b: number): number; declare function remU(a: number, b: number): number;
/** From or to an unsigned whole number: f64.convert_i32_u, i64.extend_i32_u, i32.trunc_sat_f64_u .. */
declare function f64U(x: number): f64; declare function f32U(x: number): f32;
declare function i32U(x: number): i32; declare function i64U(x: number): i64;
/** Bits of an i32 or an i64: how many zeros lead, how many end it, how many ones; turned left and right by b. */
declare function clz(x: number): number; declare function ctz(x: number): number; declare function popcnt(x: number): number;
declare function rotl(a: number, b: number): number; declare function rotr(a: number, b: number): number;
/** The bits of a float as a whole number and back (i32.reinterpret_f32 ..): nothing is computed. */
declare function f32Bits(x: f32): i32; declare function f32OfBits(x: i32): f32;
declare function f64Bits(x: f64): i64; declare function f64OfBits(x: i64): f64;
/**
 * A string is one of JavaScript: + === < length charCodeAt substring, `${a}` of a string or an i32, and String.fromCharCode, each a JS
 * string builtin. charCodeAt outside the string traps; substring reads its numbers as unsigned and gives "" where from is after to.
 * Its UTF-16 units from [from] up to [to], and all of them into [a] from [at] on; the length.
 */
declare function fromCharCodeArray(a: u16[], from: i32, to: i32): string;
declare function intoCharCodeArray(s: string, a: u16[], at: i32): i32;
/**
 * Stops the program (unreachable). The code is told first to the reporter, where the program declares one:
 *   declare module "wts" { export function fail(code: i32): void; }, and import { fail } from "wts"
 * [message]: a text written out, for the table of codes that the tool writes (--codes); the module does not have it. Without a code the
 * place gets a number of its own.
 */
/** `instanceof` for a copy of a generic or an array: is<List<i32>>(x). */
declare function is<T>(x: unknown): x is T;
/** The number of a class, a constant: a key for what is kept by class. Another build may give another. */
declare function typeId<T>(): i32;
declare function trap(message: string): never;
declare function trap(code: i32, message?: string): never;
declare function assert(condition: bool, message: string): asserts condition;
declare function assert(condition: bool, code: i32, message?: string): asserts condition;
/** A class with length and at(i) that `for (const x of list)` goes over: declare readonly [Symbol.iterator]: ByIndex<T>; */
type ByIndex<T> = () => Iterator<T, undefined>;
/** Of Math: max min sqrt abs floor ceil trunc and copysign, one instruction of f64 or f32 each. The others have no instruction. */
interface Math { copysign(x: number, sign: number): number }
/** The features of Wasm that a build may turn on (wtsc --features=threads,multiMemory). What every engine with Wasm GC has is no feature. */
type FeatureName = "exceptions" | "exceptionsLegacy" | "jsString" | "jsStringImports" | "jspi" | "memory64" | "multiMemory" | "relaxedSimd" | "threads";
/** Whether the build has the feature: known when the module is made, so if ($wts.feature.threads) { .. } keeps one side only. Names that start with $ are those of the compiler. */
/** What `--define NAME=value` says: the build adds its names to this interface (a file that it writes beside this one). */
interface WtsDefine {}
/** All that the compiler gives a source by name: `$wts.feature.threads`, `$wts.define.NAME`. `$wts` is the one name that no declaration has. */
declare const $wts: { readonly feature: { readonly [F in FeatureName]: boolean }; readonly define: WtsDefine };
/** What a thing may hang on: a feature (`"feature.threads"`) or a bool that the build defines (`"define.NAME"`, --define NAME=true). */
type WtsCondition = `feature.${FeatureName}` | `define.${keyof WtsDefine & string}`;
/** A field, a variable at the top, a parameter or a result that is there only where the condition holds; used inside if ($wts.feature.x) or if ($wts.define.NAME). */
type When<K extends WtsCondition, T> = T;
/** The mirror: there only where the condition does not hold; used inside if (!$wts.feature.x), the else of if ($wts.feature.x), the right of `||`. */
type Unless<K extends WtsCondition, T> = T;
/**
 * A function type `(a: A) => R` is a bare reference to a function: no object, nothing hidden. Only a function of the top of a file
 * and an arrow function that takes nothing from around it are one. `Closure<(a: A) => R>` is the function as an object, which holds
 * what it takes from around it (an allocation where it is made); an arrow function is one where this type is asked for.
 */
type Closure<F extends (...args: never[]) => unknown> = F;
/** What is known of a type when the module is made; in a generic function, of each of its copies. The side that is not taken is not translated. */
declare function isInteger<T>(): boolean;
declare function isFloat<T>(): boolean;
declare function isReference<T>(): boolean;
declare function isNullable<T>(): boolean;
/** Bytes of a number, a bool (4) or a v128. */
declare function sizeof<T>(): i32;
/** A number of the type, the same within one module. */
declare function typeId<T>(): i32;
/** The class that every class with a table of methods is under: a class overrides a method, or implements an interface, only when it (or a base of it) says extends VObject. A class that does not is a struct of its fields alone, and its methods are called by name. */
declare class VObject {}
/** Built in besides SIMD (docs/builtins.md; the atomic instructions are lang/atomic.d.ts). 31 bits in a reference, with no object behind it: i31(x) is ref.i31, i31.get_s(v) and i31.get_u(v) read it back. It goes where `unknown` is needed; `x as i31` and is<i31>(x) lead back. */
interface i31 { readonly __i31: unique symbol }
declare function i31(x: i32): i31;
declare namespace i31 { function get_s(v: i31): i32; function get_u(v: i31): i32; }
/** The low 8, 16 or 32 bits as a number with a sign: i32.extend8_s .. i64.extend32_s, by the type of x (extend32_s: an i64). */
declare function extend8_s(x: number): number; declare function extend16_s(x: number): number; declare function extend32_s(x: i64): i64;
/** memory.size and memory.grow, in pages of 64 KiB; memory_grow gives the pages before, or -1. */
declare function memory_size(memory?: Memory): i32;
declare function memory_grow(pages: i32, memory?: Memory): i32;
/** The condition itself. As the test of an if, a ?: or a loop it says which way is the usual one (branch hinting): advice, the result is the same. */
declare function likely(condition: bool): bool;
declare function unlikely(condition: bool): bool;
/**
 * The module itself (docs/module.md). Exported<T> on a variable, a table, a tag or a memory at the top: the module exports it under its name.
 * Start as what a function gives: nothing, and the function runs when the module is made (after the active data, before any export).
 */
type Exported<T> = T;
type Start = void;
/** `return tailcall(f(x))`: return_call (also _ref, _indirect). The frame of the caller is given up; what is called gives the caller's very type. */
declare function tailcall<T>(call: T): T;
/** global.set of a variable of another module (`export let n: i32;` there): TypeScript takes no assignment to what is imported. Reading it is its name. */
declare function global_set<T>(variable: T, value: T): void;
/** A table of Wasm: `const t: Table<(x: i32) => i32> = [f, g];` (also Table<F, initial, maximum>, Table<externref, 4> = [], Table<P | null, 4> = []). `t[i](x)` is call_indirect. */
type Table<T, Initial extends number = number, Maximum extends number = number> = readonly T[] & { readonly __initial?: Initial; readonly __maximum?: Maximum };
/** A passive segment of elements: `const S: ElemSegment<(x: i32) => i32> = [f, g];`, for table_init and elem_drop. */
type ElemSegment<T> = readonly T[];
declare function table_get<T>(table: Table<T>, index: i32): T;
declare function table_set<T>(table: Table<T>, index: i32, value: T | null): void;
declare function table_size(table: Table<unknown>): i32;
/** table.grow: the places before, or -1. The new places hold [value], null where it is left out. */
declare function table_grow<T>(table: Table<T>, places: i32, value?: T | null): i32;
declare function table_fill<T>(table: Table<T>, index: i32, value: T | null, count: i32): void;
declare function table_copy<T>(to: Table<T>, toIndex: i32, from: Table<T>, fromIndex: i32, count: i32): void;
declare function table_init<T>(table: Table<T>, segment: ElemSegment<T>, to: i32, from: i32, count: i32): void;
declare function elem_drop(segment: ElemSegment<unknown>): void;
/** A tag of Wasm exceptions: `const Oops = new Tag<[i32, f64]>();`, `throw Oops.with(1, 2.5)`, `catch (e) { const [a, b] = Oops.caught(e); .. }`. */
declare class Tag<T extends readonly unknown[]> { private readonly __tag: T; with(...values: T): Error; caught(e: unknown): T; is(e: unknown): boolean; }
/** A memory of the module's own: `const heap = new Memory(1, 4);` pages of 64 KiB at first, and at most. */
declare const Memory: { new (initialPages: i32, maximumPages?: i32): Memory };
/** The same, shared with the threads that it is handed to (feature threads): it says how many pages at most. */
declare const SharedMemory: { new (initialPages: i32, maximumPages: i32): SharedMemory };
/** The same with addresses of 64 bits (feature memory64). */
declare const Memory64: { new (initialPages: i64, maximumPages?: i64): Memory64 };
declare const SharedMemory64: { new (initialPages: i64, maximumPages: i64): SharedMemory64 };
/** Active data: `const T: DataSegment<f32> = data_at(memory, 1024, [0.5, 1.5]);` is in the memory when the module is made, with no code. Not on a SharedMemory. */
declare function data_at<T>(memory: Memory, address: i32 | i64, values: readonly T[]): DataSegment<T>;
