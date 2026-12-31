// SIMD of WebAssembly TypeScript. Written by `wtsc simd-dts` from compiler/src/simd.table: not by hand. docs/simd.md says more.
/** 128 bits, read as lanes by the instruction: a local, a parameter, a result, a field, what an array holds, a variable at the top. Never null, never `unknown`. */
interface v128 { readonly __v128: unique symbol }
declare namespace v128 {
  /** v128.load */
  function load(address: i32, offset?: i32 | Memory, memory?: Memory): v128;
  /** v128.load8x8_s */
  function load8x8_s(address: i32, offset?: i32 | Memory, memory?: Memory): v128;
  /** v128.load8x8_u */
  function load8x8_u(address: i32, offset?: i32 | Memory, memory?: Memory): v128;
  /** v128.load16x4_s */
  function load16x4_s(address: i32, offset?: i32 | Memory, memory?: Memory): v128;
  /** v128.load16x4_u */
  function load16x4_u(address: i32, offset?: i32 | Memory, memory?: Memory): v128;
  /** v128.load32x2_s */
  function load32x2_s(address: i32, offset?: i32 | Memory, memory?: Memory): v128;
  /** v128.load32x2_u */
  function load32x2_u(address: i32, offset?: i32 | Memory, memory?: Memory): v128;
  /** v128.load8_splat */
  function load8_splat(address: i32, offset?: i32 | Memory, memory?: Memory): v128;
  /** v128.load16_splat */
  function load16_splat(address: i32, offset?: i32 | Memory, memory?: Memory): v128;
  /** v128.load32_splat */
  function load32_splat(address: i32, offset?: i32 | Memory, memory?: Memory): v128;
  /** v128.load64_splat */
  function load64_splat(address: i32, offset?: i32 | Memory, memory?: Memory): v128;
  /** v128.load32_zero */
  function load32_zero(address: i32, offset?: i32 | Memory, memory?: Memory): v128;
  /** v128.load64_zero */
  function load64_zero(address: i32, offset?: i32 | Memory, memory?: Memory): v128;
  /** v128.store */
  function store(address: i32, a: v128, offset?: i32 | Memory, memory?: Memory): void;
  /** v128.load8_lane */
  function load8_lane(address: i32, a: v128, lane: i32, offset?: i32 | Memory, memory?: Memory): v128;
  /** v128.load16_lane */
  function load16_lane(address: i32, a: v128, lane: i32, offset?: i32 | Memory, memory?: Memory): v128;
  /** v128.load32_lane */
  function load32_lane(address: i32, a: v128, lane: i32, offset?: i32 | Memory, memory?: Memory): v128;
  /** v128.load64_lane */
  function load64_lane(address: i32, a: v128, lane: i32, offset?: i32 | Memory, memory?: Memory): v128;
  /** v128.store8_lane */
  function store8_lane(address: i32, a: v128, lane: i32, offset?: i32 | Memory, memory?: Memory): void;
  /** v128.store16_lane */
  function store16_lane(address: i32, a: v128, lane: i32, offset?: i32 | Memory, memory?: Memory): void;
  /** v128.store32_lane */
  function store32_lane(address: i32, a: v128, lane: i32, offset?: i32 | Memory, memory?: Memory): void;
  /** v128.store64_lane */
  function store64_lane(address: i32, a: v128, lane: i32, offset?: i32 | Memory, memory?: Memory): void;
  /** v128.const */
  function i8x16(l0: i32, l1: i32, l2: i32, l3: i32, l4: i32, l5: i32, l6: i32, l7: i32, l8: i32, l9: i32, l10: i32, l11: i32, l12: i32, l13: i32, l14: i32, l15: i32): v128;
  /** v128.const */
  function i16x8(l0: i32, l1: i32, l2: i32, l3: i32, l4: i32, l5: i32, l6: i32, l7: i32): v128;
  /** v128.const */
  function i32x4(l0: i32, l1: i32, l2: i32, l3: i32): v128;
  /** v128.const */
  function i64x2(l0: i64, l1: i64): v128;
  /** v128.const */
  function f32x4(l0: f32, l1: f32, l2: f32, l3: f32): v128;
  /** v128.const */
  function f64x2(l0: f64, l1: f64): v128;
  /** v128.not */
  function not(a: v128): v128;
  /** v128.and */
  function and(a: v128, b: v128): v128;
  /** v128.andnot */
  function andnot(a: v128, b: v128): v128;
  /** v128.or */
  function or(a: v128, b: v128): v128;
  /** v128.xor */
  function xor(a: v128, b: v128): v128;
  /** v128.bitselect */
  function bitselect(a: v128, b: v128, c: v128): v128;
  /** v128.any_true */
  function any_true(a: v128): bool;
}
declare namespace i8x16 {
  /** i8x16.splat */
  function splat(x: i32): v128;
  /** i8x16.extract_lane_s */
  function extract_lane_s(a: v128, lane: i32): i32;
  /** i8x16.extract_lane_u */
  function extract_lane_u(a: v128, lane: i32): i32;
  /** i8x16.replace_lane */
  function replace_lane(a: v128, lane: i32, x: i32): v128;
  /** i8x16.shuffle */
  function shuffle(a: v128, b: v128, l0: i32, l1: i32, l2: i32, l3: i32, l4: i32, l5: i32, l6: i32, l7: i32, l8: i32, l9: i32, l10: i32, l11: i32, l12: i32, l13: i32, l14: i32, l15: i32): v128;
  /** i8x16.swizzle */
  function swizzle(a: v128, b: v128): v128;
  /** i8x16.eq */
  function eq(a: v128, b: v128): v128;
  /** i8x16.ne */
  function ne(a: v128, b: v128): v128;
  /** i8x16.lt_s */
  function lt_s(a: v128, b: v128): v128;
  /** i8x16.lt_u */
  function lt_u(a: v128, b: v128): v128;
  /** i8x16.gt_s */
  function gt_s(a: v128, b: v128): v128;
  /** i8x16.gt_u */
  function gt_u(a: v128, b: v128): v128;
  /** i8x16.le_s */
  function le_s(a: v128, b: v128): v128;
  /** i8x16.le_u */
  function le_u(a: v128, b: v128): v128;
  /** i8x16.ge_s */
  function ge_s(a: v128, b: v128): v128;
  /** i8x16.ge_u */
  function ge_u(a: v128, b: v128): v128;
  /** i8x16.add */
  function add(a: v128, b: v128): v128;
  /** i8x16.sub */
  function sub(a: v128, b: v128): v128;
  /** i8x16.min_s */
  function min_s(a: v128, b: v128): v128;
  /** i8x16.min_u */
  function min_u(a: v128, b: v128): v128;
  /** i8x16.max_s */
  function max_s(a: v128, b: v128): v128;
  /** i8x16.max_u */
  function max_u(a: v128, b: v128): v128;
  /** i8x16.add_sat_s */
  function add_sat_s(a: v128, b: v128): v128;
  /** i8x16.add_sat_u */
  function add_sat_u(a: v128, b: v128): v128;
  /** i8x16.sub_sat_s */
  function sub_sat_s(a: v128, b: v128): v128;
  /** i8x16.sub_sat_u */
  function sub_sat_u(a: v128, b: v128): v128;
  /** i8x16.avgr_u */
  function avgr_u(a: v128, b: v128): v128;
  /** i8x16.abs */
  function abs(a: v128): v128;
  /** i8x16.neg */
  function neg(a: v128): v128;
  /** i8x16.popcnt */
  function popcnt(a: v128): v128;
  /** i8x16.all_true */
  function all_true(a: v128): bool;
  /** i8x16.bitmask */
  function bitmask(a: v128): i32;
  /** i8x16.shl */
  function shl(a: v128, count: i32): v128;
  /** i8x16.shr_s */
  function shr_s(a: v128, count: i32): v128;
  /** i8x16.shr_u */
  function shr_u(a: v128, count: i32): v128;
  /** i8x16.narrow_i16x8_s */
  function narrow_i16x8_s(a: v128, b: v128): v128;
  /** i8x16.narrow_i16x8_u */
  function narrow_i16x8_u(a: v128, b: v128): v128;
  /** i8x16.relaxed_swizzle Relaxed SIMD: with --features=relaxedSimd only. */
  function relaxed_swizzle(a: v128, b: v128): v128;
  /** i8x16.relaxed_laneselect Relaxed SIMD: with --features=relaxedSimd only. */
  function relaxed_laneselect(a: v128, b: v128, c: v128): v128;
}
declare namespace i16x8 {
  /** i16x8.splat */
  function splat(x: i32): v128;
  /** i16x8.extract_lane_s */
  function extract_lane_s(a: v128, lane: i32): i32;
  /** i16x8.extract_lane_u */
  function extract_lane_u(a: v128, lane: i32): i32;
  /** i16x8.replace_lane */
  function replace_lane(a: v128, lane: i32, x: i32): v128;
  /** i16x8.eq */
  function eq(a: v128, b: v128): v128;
  /** i16x8.ne */
  function ne(a: v128, b: v128): v128;
  /** i16x8.lt_s */
  function lt_s(a: v128, b: v128): v128;
  /** i16x8.lt_u */
  function lt_u(a: v128, b: v128): v128;
  /** i16x8.gt_s */
  function gt_s(a: v128, b: v128): v128;
  /** i16x8.gt_u */
  function gt_u(a: v128, b: v128): v128;
  /** i16x8.le_s */
  function le_s(a: v128, b: v128): v128;
  /** i16x8.le_u */
  function le_u(a: v128, b: v128): v128;
  /** i16x8.ge_s */
  function ge_s(a: v128, b: v128): v128;
  /** i16x8.ge_u */
  function ge_u(a: v128, b: v128): v128;
  /** i16x8.add */
  function add(a: v128, b: v128): v128;
  /** i16x8.sub */
  function sub(a: v128, b: v128): v128;
  /** i16x8.min_s */
  function min_s(a: v128, b: v128): v128;
  /** i16x8.min_u */
  function min_u(a: v128, b: v128): v128;
  /** i16x8.max_s */
  function max_s(a: v128, b: v128): v128;
  /** i16x8.max_u */
  function max_u(a: v128, b: v128): v128;
  /** i16x8.mul */
  function mul(a: v128, b: v128): v128;
  /** i16x8.add_sat_s */
  function add_sat_s(a: v128, b: v128): v128;
  /** i16x8.add_sat_u */
  function add_sat_u(a: v128, b: v128): v128;
  /** i16x8.sub_sat_s */
  function sub_sat_s(a: v128, b: v128): v128;
  /** i16x8.sub_sat_u */
  function sub_sat_u(a: v128, b: v128): v128;
  /** i16x8.avgr_u */
  function avgr_u(a: v128, b: v128): v128;
  /** i16x8.abs */
  function abs(a: v128): v128;
  /** i16x8.neg */
  function neg(a: v128): v128;
  /** i16x8.all_true */
  function all_true(a: v128): bool;
  /** i16x8.bitmask */
  function bitmask(a: v128): i32;
  /** i16x8.shl */
  function shl(a: v128, count: i32): v128;
  /** i16x8.shr_s */
  function shr_s(a: v128, count: i32): v128;
  /** i16x8.shr_u */
  function shr_u(a: v128, count: i32): v128;
  /** i16x8.narrow_i32x4_s */
  function narrow_i32x4_s(a: v128, b: v128): v128;
  /** i16x8.narrow_i32x4_u */
  function narrow_i32x4_u(a: v128, b: v128): v128;
  /** i16x8.q15mulr_sat_s */
  function q15mulr_sat_s(a: v128, b: v128): v128;
  /** i16x8.extmul_low_i8x16_s */
  function extmul_low_i8x16_s(a: v128, b: v128): v128;
  /** i16x8.extmul_high_i8x16_s */
  function extmul_high_i8x16_s(a: v128, b: v128): v128;
  /** i16x8.extmul_low_i8x16_u */
  function extmul_low_i8x16_u(a: v128, b: v128): v128;
  /** i16x8.extmul_high_i8x16_u */
  function extmul_high_i8x16_u(a: v128, b: v128): v128;
  /** i16x8.extend_low_i8x16_s */
  function extend_low_i8x16_s(a: v128): v128;
  /** i16x8.extend_high_i8x16_s */
  function extend_high_i8x16_s(a: v128): v128;
  /** i16x8.extend_low_i8x16_u */
  function extend_low_i8x16_u(a: v128): v128;
  /** i16x8.extend_high_i8x16_u */
  function extend_high_i8x16_u(a: v128): v128;
  /** i16x8.extadd_pairwise_i8x16_s */
  function extadd_pairwise_i8x16_s(a: v128): v128;
  /** i16x8.extadd_pairwise_i8x16_u */
  function extadd_pairwise_i8x16_u(a: v128): v128;
  /** i16x8.relaxed_laneselect Relaxed SIMD: with --features=relaxedSimd only. */
  function relaxed_laneselect(a: v128, b: v128, c: v128): v128;
  /** i16x8.relaxed_q15mulr_s Relaxed SIMD: with --features=relaxedSimd only. */
  function relaxed_q15mulr_s(a: v128, b: v128): v128;
  /** i16x8.relaxed_dot_i8x16_i7x16_s Relaxed SIMD: with --features=relaxedSimd only. */
  function relaxed_dot_i8x16_i7x16_s(a: v128, b: v128): v128;
}
declare namespace i32x4 {
  /** i32x4.splat */
  function splat(x: i32): v128;
  /** i32x4.extract_lane */
  function extract_lane(a: v128, lane: i32): i32;
  /** i32x4.replace_lane */
  function replace_lane(a: v128, lane: i32, x: i32): v128;
  /** i32x4.eq */
  function eq(a: v128, b: v128): v128;
  /** i32x4.ne */
  function ne(a: v128, b: v128): v128;
  /** i32x4.lt_s */
  function lt_s(a: v128, b: v128): v128;
  /** i32x4.lt_u */
  function lt_u(a: v128, b: v128): v128;
  /** i32x4.gt_s */
  function gt_s(a: v128, b: v128): v128;
  /** i32x4.gt_u */
  function gt_u(a: v128, b: v128): v128;
  /** i32x4.le_s */
  function le_s(a: v128, b: v128): v128;
  /** i32x4.le_u */
  function le_u(a: v128, b: v128): v128;
  /** i32x4.ge_s */
  function ge_s(a: v128, b: v128): v128;
  /** i32x4.ge_u */
  function ge_u(a: v128, b: v128): v128;
  /** i32x4.add */
  function add(a: v128, b: v128): v128;
  /** i32x4.sub */
  function sub(a: v128, b: v128): v128;
  /** i32x4.min_s */
  function min_s(a: v128, b: v128): v128;
  /** i32x4.min_u */
  function min_u(a: v128, b: v128): v128;
  /** i32x4.max_s */
  function max_s(a: v128, b: v128): v128;
  /** i32x4.max_u */
  function max_u(a: v128, b: v128): v128;
  /** i32x4.mul */
  function mul(a: v128, b: v128): v128;
  /** i32x4.abs */
  function abs(a: v128): v128;
  /** i32x4.neg */
  function neg(a: v128): v128;
  /** i32x4.all_true */
  function all_true(a: v128): bool;
  /** i32x4.bitmask */
  function bitmask(a: v128): i32;
  /** i32x4.shl */
  function shl(a: v128, count: i32): v128;
  /** i32x4.shr_s */
  function shr_s(a: v128, count: i32): v128;
  /** i32x4.shr_u */
  function shr_u(a: v128, count: i32): v128;
  /** i32x4.dot_i16x8_s */
  function dot_i16x8_s(a: v128, b: v128): v128;
  /** i32x4.extmul_low_i16x8_s */
  function extmul_low_i16x8_s(a: v128, b: v128): v128;
  /** i32x4.extmul_high_i16x8_s */
  function extmul_high_i16x8_s(a: v128, b: v128): v128;
  /** i32x4.extmul_low_i16x8_u */
  function extmul_low_i16x8_u(a: v128, b: v128): v128;
  /** i32x4.extmul_high_i16x8_u */
  function extmul_high_i16x8_u(a: v128, b: v128): v128;
  /** i32x4.extend_low_i16x8_s */
  function extend_low_i16x8_s(a: v128): v128;
  /** i32x4.extend_high_i16x8_s */
  function extend_high_i16x8_s(a: v128): v128;
  /** i32x4.extend_low_i16x8_u */
  function extend_low_i16x8_u(a: v128): v128;
  /** i32x4.extend_high_i16x8_u */
  function extend_high_i16x8_u(a: v128): v128;
  /** i32x4.extadd_pairwise_i16x8_s */
  function extadd_pairwise_i16x8_s(a: v128): v128;
  /** i32x4.extadd_pairwise_i16x8_u */
  function extadd_pairwise_i16x8_u(a: v128): v128;
  /** i32x4.trunc_sat_f32x4_s */
  function trunc_sat_f32x4_s(a: v128): v128;
  /** i32x4.trunc_sat_f32x4_u */
  function trunc_sat_f32x4_u(a: v128): v128;
  /** i32x4.trunc_sat_f64x2_s_zero */
  function trunc_sat_f64x2_s_zero(a: v128): v128;
  /** i32x4.trunc_sat_f64x2_u_zero */
  function trunc_sat_f64x2_u_zero(a: v128): v128;
  /** i32x4.relaxed_laneselect Relaxed SIMD: with --features=relaxedSimd only. */
  function relaxed_laneselect(a: v128, b: v128, c: v128): v128;
  /** i32x4.relaxed_trunc_f32x4_s Relaxed SIMD: with --features=relaxedSimd only. */
  function relaxed_trunc_f32x4_s(a: v128): v128;
  /** i32x4.relaxed_trunc_f32x4_u Relaxed SIMD: with --features=relaxedSimd only. */
  function relaxed_trunc_f32x4_u(a: v128): v128;
  /** i32x4.relaxed_trunc_f64x2_s_zero Relaxed SIMD: with --features=relaxedSimd only. */
  function relaxed_trunc_f64x2_s_zero(a: v128): v128;
  /** i32x4.relaxed_trunc_f64x2_u_zero Relaxed SIMD: with --features=relaxedSimd only. */
  function relaxed_trunc_f64x2_u_zero(a: v128): v128;
  /** i32x4.relaxed_dot_i8x16_i7x16_add_s Relaxed SIMD: with --features=relaxedSimd only. */
  function relaxed_dot_i8x16_i7x16_add_s(a: v128, b: v128, c: v128): v128;
}
declare namespace i64x2 {
  /** i64x2.splat */
  function splat(x: i64): v128;
  /** i64x2.extract_lane */
  function extract_lane(a: v128, lane: i32): i64;
  /** i64x2.replace_lane */
  function replace_lane(a: v128, lane: i32, x: i64): v128;
  /** i64x2.eq */
  function eq(a: v128, b: v128): v128;
  /** i64x2.ne */
  function ne(a: v128, b: v128): v128;
  /** i64x2.lt_s */
  function lt_s(a: v128, b: v128): v128;
  /** i64x2.gt_s */
  function gt_s(a: v128, b: v128): v128;
  /** i64x2.le_s */
  function le_s(a: v128, b: v128): v128;
  /** i64x2.ge_s */
  function ge_s(a: v128, b: v128): v128;
  /** i64x2.add */
  function add(a: v128, b: v128): v128;
  /** i64x2.sub */
  function sub(a: v128, b: v128): v128;
  /** i64x2.mul */
  function mul(a: v128, b: v128): v128;
  /** i64x2.abs */
  function abs(a: v128): v128;
  /** i64x2.neg */
  function neg(a: v128): v128;
  /** i64x2.all_true */
  function all_true(a: v128): bool;
  /** i64x2.bitmask */
  function bitmask(a: v128): i32;
  /** i64x2.shl */
  function shl(a: v128, count: i32): v128;
  /** i64x2.shr_s */
  function shr_s(a: v128, count: i32): v128;
  /** i64x2.shr_u */
  function shr_u(a: v128, count: i32): v128;
  /** i64x2.extmul_low_i32x4_s */
  function extmul_low_i32x4_s(a: v128, b: v128): v128;
  /** i64x2.extmul_high_i32x4_s */
  function extmul_high_i32x4_s(a: v128, b: v128): v128;
  /** i64x2.extmul_low_i32x4_u */
  function extmul_low_i32x4_u(a: v128, b: v128): v128;
  /** i64x2.extmul_high_i32x4_u */
  function extmul_high_i32x4_u(a: v128, b: v128): v128;
  /** i64x2.extend_low_i32x4_s */
  function extend_low_i32x4_s(a: v128): v128;
  /** i64x2.extend_high_i32x4_s */
  function extend_high_i32x4_s(a: v128): v128;
  /** i64x2.extend_low_i32x4_u */
  function extend_low_i32x4_u(a: v128): v128;
  /** i64x2.extend_high_i32x4_u */
  function extend_high_i32x4_u(a: v128): v128;
  /** i64x2.relaxed_laneselect Relaxed SIMD: with --features=relaxedSimd only. */
  function relaxed_laneselect(a: v128, b: v128, c: v128): v128;
}
declare namespace f32x4 {
  /** f32x4.splat */
  function splat(x: f32): v128;
  /** f32x4.extract_lane */
  function extract_lane(a: v128, lane: i32): f32;
  /** f32x4.replace_lane */
  function replace_lane(a: v128, lane: i32, x: f32): v128;
  /** f32x4.eq */
  function eq(a: v128, b: v128): v128;
  /** f32x4.ne */
  function ne(a: v128, b: v128): v128;
  /** f32x4.lt */
  function lt(a: v128, b: v128): v128;
  /** f32x4.gt */
  function gt(a: v128, b: v128): v128;
  /** f32x4.le */
  function le(a: v128, b: v128): v128;
  /** f32x4.ge */
  function ge(a: v128, b: v128): v128;
  /** f32x4.add */
  function add(a: v128, b: v128): v128;
  /** f32x4.sub */
  function sub(a: v128, b: v128): v128;
  /** f32x4.mul */
  function mul(a: v128, b: v128): v128;
  /** f32x4.div */
  function div(a: v128, b: v128): v128;
  /** f32x4.min */
  function min(a: v128, b: v128): v128;
  /** f32x4.max */
  function max(a: v128, b: v128): v128;
  /** f32x4.pmin */
  function pmin(a: v128, b: v128): v128;
  /** f32x4.pmax */
  function pmax(a: v128, b: v128): v128;
  /** f32x4.abs */
  function abs(a: v128): v128;
  /** f32x4.neg */
  function neg(a: v128): v128;
  /** f32x4.sqrt */
  function sqrt(a: v128): v128;
  /** f32x4.ceil */
  function ceil(a: v128): v128;
  /** f32x4.floor */
  function floor(a: v128): v128;
  /** f32x4.trunc */
  function trunc(a: v128): v128;
  /** f32x4.nearest */
  function nearest(a: v128): v128;
  /** f32x4.convert_i32x4_s */
  function convert_i32x4_s(a: v128): v128;
  /** f32x4.convert_i32x4_u */
  function convert_i32x4_u(a: v128): v128;
  /** f32x4.demote_f64x2_zero */
  function demote_f64x2_zero(a: v128): v128;
  /** f32x4.relaxed_madd Relaxed SIMD: with --features=relaxedSimd only. */
  function relaxed_madd(a: v128, b: v128, c: v128): v128;
  /** f32x4.relaxed_nmadd Relaxed SIMD: with --features=relaxedSimd only. */
  function relaxed_nmadd(a: v128, b: v128, c: v128): v128;
  /** f32x4.relaxed_min Relaxed SIMD: with --features=relaxedSimd only. */
  function relaxed_min(a: v128, b: v128): v128;
  /** f32x4.relaxed_max Relaxed SIMD: with --features=relaxedSimd only. */
  function relaxed_max(a: v128, b: v128): v128;
}
declare namespace f64x2 {
  /** f64x2.splat */
  function splat(x: f64): v128;
  /** f64x2.extract_lane */
  function extract_lane(a: v128, lane: i32): f64;
  /** f64x2.replace_lane */
  function replace_lane(a: v128, lane: i32, x: f64): v128;
  /** f64x2.eq */
  function eq(a: v128, b: v128): v128;
  /** f64x2.ne */
  function ne(a: v128, b: v128): v128;
  /** f64x2.lt */
  function lt(a: v128, b: v128): v128;
  /** f64x2.gt */
  function gt(a: v128, b: v128): v128;
  /** f64x2.le */
  function le(a: v128, b: v128): v128;
  /** f64x2.ge */
  function ge(a: v128, b: v128): v128;
  /** f64x2.add */
  function add(a: v128, b: v128): v128;
  /** f64x2.sub */
  function sub(a: v128, b: v128): v128;
  /** f64x2.mul */
  function mul(a: v128, b: v128): v128;
  /** f64x2.div */
  function div(a: v128, b: v128): v128;
  /** f64x2.min */
  function min(a: v128, b: v128): v128;
  /** f64x2.max */
  function max(a: v128, b: v128): v128;
  /** f64x2.pmin */
  function pmin(a: v128, b: v128): v128;
  /** f64x2.pmax */
  function pmax(a: v128, b: v128): v128;
  /** f64x2.abs */
  function abs(a: v128): v128;
  /** f64x2.neg */
  function neg(a: v128): v128;
  /** f64x2.sqrt */
  function sqrt(a: v128): v128;
  /** f64x2.ceil */
  function ceil(a: v128): v128;
  /** f64x2.floor */
  function floor(a: v128): v128;
  /** f64x2.trunc */
  function trunc(a: v128): v128;
  /** f64x2.nearest */
  function nearest(a: v128): v128;
  /** f64x2.convert_low_i32x4_s */
  function convert_low_i32x4_s(a: v128): v128;
  /** f64x2.convert_low_i32x4_u */
  function convert_low_i32x4_u(a: v128): v128;
  /** f64x2.promote_low_f32x4 */
  function promote_low_f32x4(a: v128): v128;
  /** f64x2.relaxed_madd Relaxed SIMD: with --features=relaxedSimd only. */
  function relaxed_madd(a: v128, b: v128, c: v128): v128;
  /** f64x2.relaxed_nmadd Relaxed SIMD: with --features=relaxedSimd only. */
  function relaxed_nmadd(a: v128, b: v128, c: v128): v128;
  /** f64x2.relaxed_min Relaxed SIMD: with --features=relaxedSimd only. */
  function relaxed_min(a: v128, b: v128): v128;
  /** f64x2.relaxed_max Relaxed SIMD: with --features=relaxedSimd only. */
  function relaxed_max(a: v128, b: v128): v128;
}
