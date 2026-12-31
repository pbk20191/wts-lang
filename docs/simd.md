# SIMD

Written by `wtsc simd-doc` from `compiler/src/simd.table`: not by hand. 241 calls of fixed-width SIMD, always there, and 20 of relaxed SIMD.

`v128` is a type of its own: 128 bits that an instruction reads as lanes. It is the type of a local, a parameter, a result, a field of a class, what an array holds (`v128[]`) and a variable at the top (which starts as zero or as a constant, `v128.i32x4(1, 2, 3, 4)`). It is never null (`v128 | null` is refused), and it is no `unknown`. No operator takes it: every instruction is a call, `namespace.name(..)`, named as the instruction is (and as AssemblyScript names it), and is that one instruction.

- A lane (`lane`, `l0` ..) is an immediate of the instruction: a constant from 0 up to the count of lanes, checked when translated.
- `v128.i8x16(..)` .. `v128.f64x2(..)` are `v128.const`: every lane is a constant written out.
- What reads or writes a memory takes, after its own arguments, an offset (a constant) and a memory, as `load_f32` does: `v128.load(address, 16, memory)`.
- `all_true` and `any_true` give a bool.
- Relaxed SIMD gives results that differ between machines. It is refused unless the compiler is given `--features=relaxedSimd`, and the module then needs a browser that has it.
- Binaryen: `--enable-simd` (and `--enable-relaxed-simd` for those), never `--all-features`.

## Fixed-width SIMD

| Call | Result | Instruction |
| --- | --- | --- |
| `v128.load(address: i32, offset?, memory?)` | `v128` | `v128.load` |
| `v128.load8x8_s(address: i32, offset?, memory?)` | `v128` | `v128.load8x8_s` |
| `v128.load8x8_u(address: i32, offset?, memory?)` | `v128` | `v128.load8x8_u` |
| `v128.load16x4_s(address: i32, offset?, memory?)` | `v128` | `v128.load16x4_s` |
| `v128.load16x4_u(address: i32, offset?, memory?)` | `v128` | `v128.load16x4_u` |
| `v128.load32x2_s(address: i32, offset?, memory?)` | `v128` | `v128.load32x2_s` |
| `v128.load32x2_u(address: i32, offset?, memory?)` | `v128` | `v128.load32x2_u` |
| `v128.load8_splat(address: i32, offset?, memory?)` | `v128` | `v128.load8_splat` |
| `v128.load16_splat(address: i32, offset?, memory?)` | `v128` | `v128.load16_splat` |
| `v128.load32_splat(address: i32, offset?, memory?)` | `v128` | `v128.load32_splat` |
| `v128.load64_splat(address: i32, offset?, memory?)` | `v128` | `v128.load64_splat` |
| `v128.load32_zero(address: i32, offset?, memory?)` | `v128` | `v128.load32_zero` |
| `v128.load64_zero(address: i32, offset?, memory?)` | `v128` | `v128.load64_zero` |
| `v128.store(address: i32, a: v128, offset?, memory?)` | `void` | `v128.store` |
| `v128.load8_lane(address: i32, a: v128, lane: i32, offset?, memory?)` | `v128` | `v128.load8_lane` |
| `v128.load16_lane(address: i32, a: v128, lane: i32, offset?, memory?)` | `v128` | `v128.load16_lane` |
| `v128.load32_lane(address: i32, a: v128, lane: i32, offset?, memory?)` | `v128` | `v128.load32_lane` |
| `v128.load64_lane(address: i32, a: v128, lane: i32, offset?, memory?)` | `v128` | `v128.load64_lane` |
| `v128.store8_lane(address: i32, a: v128, lane: i32, offset?, memory?)` | `void` | `v128.store8_lane` |
| `v128.store16_lane(address: i32, a: v128, lane: i32, offset?, memory?)` | `void` | `v128.store16_lane` |
| `v128.store32_lane(address: i32, a: v128, lane: i32, offset?, memory?)` | `void` | `v128.store32_lane` |
| `v128.store64_lane(address: i32, a: v128, lane: i32, offset?, memory?)` | `void` | `v128.store64_lane` |
| `v128.i8x16(l0: i32, l1: i32, l2: i32, l3: i32, l4: i32, l5: i32, l6: i32, l7: i32, l8: i32, l9: i32, l10: i32, l11: i32, l12: i32, l13: i32, l14: i32, l15: i32)` | `v128` | `v128.const` |
| `v128.i16x8(l0: i32, l1: i32, l2: i32, l3: i32, l4: i32, l5: i32, l6: i32, l7: i32)` | `v128` | `v128.const` |
| `v128.i32x4(l0: i32, l1: i32, l2: i32, l3: i32)` | `v128` | `v128.const` |
| `v128.i64x2(l0: i64, l1: i64)` | `v128` | `v128.const` |
| `v128.f32x4(l0: f32, l1: f32, l2: f32, l3: f32)` | `v128` | `v128.const` |
| `v128.f64x2(l0: f64, l1: f64)` | `v128` | `v128.const` |
| `v128.not(a: v128)` | `v128` | `v128.not` |
| `v128.and(a: v128, b: v128)` | `v128` | `v128.and` |
| `v128.andnot(a: v128, b: v128)` | `v128` | `v128.andnot` |
| `v128.or(a: v128, b: v128)` | `v128` | `v128.or` |
| `v128.xor(a: v128, b: v128)` | `v128` | `v128.xor` |
| `v128.bitselect(a: v128, b: v128, c: v128)` | `v128` | `v128.bitselect` |
| `v128.any_true(a: v128)` | `bool` | `v128.any_true` |
| `i8x16.splat(x: i32)` | `v128` | `i8x16.splat` |
| `i16x8.splat(x: i32)` | `v128` | `i16x8.splat` |
| `i32x4.splat(x: i32)` | `v128` | `i32x4.splat` |
| `i64x2.splat(x: i64)` | `v128` | `i64x2.splat` |
| `f32x4.splat(x: f32)` | `v128` | `f32x4.splat` |
| `f64x2.splat(x: f64)` | `v128` | `f64x2.splat` |
| `i8x16.extract_lane_s(a: v128, lane: i32)` | `i32` | `i8x16.extract_lane_s` |
| `i8x16.extract_lane_u(a: v128, lane: i32)` | `i32` | `i8x16.extract_lane_u` |
| `i16x8.extract_lane_s(a: v128, lane: i32)` | `i32` | `i16x8.extract_lane_s` |
| `i16x8.extract_lane_u(a: v128, lane: i32)` | `i32` | `i16x8.extract_lane_u` |
| `i32x4.extract_lane(a: v128, lane: i32)` | `i32` | `i32x4.extract_lane` |
| `i64x2.extract_lane(a: v128, lane: i32)` | `i64` | `i64x2.extract_lane` |
| `f32x4.extract_lane(a: v128, lane: i32)` | `f32` | `f32x4.extract_lane` |
| `f64x2.extract_lane(a: v128, lane: i32)` | `f64` | `f64x2.extract_lane` |
| `i8x16.replace_lane(a: v128, lane: i32, x: i32)` | `v128` | `i8x16.replace_lane` |
| `i16x8.replace_lane(a: v128, lane: i32, x: i32)` | `v128` | `i16x8.replace_lane` |
| `i32x4.replace_lane(a: v128, lane: i32, x: i32)` | `v128` | `i32x4.replace_lane` |
| `i64x2.replace_lane(a: v128, lane: i32, x: i64)` | `v128` | `i64x2.replace_lane` |
| `f32x4.replace_lane(a: v128, lane: i32, x: f32)` | `v128` | `f32x4.replace_lane` |
| `f64x2.replace_lane(a: v128, lane: i32, x: f64)` | `v128` | `f64x2.replace_lane` |
| `i8x16.shuffle(a: v128, b: v128, l0: i32, l1: i32, l2: i32, l3: i32, l4: i32, l5: i32, l6: i32, l7: i32, l8: i32, l9: i32, l10: i32, l11: i32, l12: i32, l13: i32, l14: i32, l15: i32)` | `v128` | `i8x16.shuffle` |
| `i8x16.swizzle(a: v128, b: v128)` | `v128` | `i8x16.swizzle` |
| `i8x16.eq(a: v128, b: v128)` | `v128` | `i8x16.eq` |
| `i8x16.ne(a: v128, b: v128)` | `v128` | `i8x16.ne` |
| `i8x16.lt_s(a: v128, b: v128)` | `v128` | `i8x16.lt_s` |
| `i8x16.lt_u(a: v128, b: v128)` | `v128` | `i8x16.lt_u` |
| `i8x16.gt_s(a: v128, b: v128)` | `v128` | `i8x16.gt_s` |
| `i8x16.gt_u(a: v128, b: v128)` | `v128` | `i8x16.gt_u` |
| `i8x16.le_s(a: v128, b: v128)` | `v128` | `i8x16.le_s` |
| `i8x16.le_u(a: v128, b: v128)` | `v128` | `i8x16.le_u` |
| `i8x16.ge_s(a: v128, b: v128)` | `v128` | `i8x16.ge_s` |
| `i8x16.ge_u(a: v128, b: v128)` | `v128` | `i8x16.ge_u` |
| `i8x16.add(a: v128, b: v128)` | `v128` | `i8x16.add` |
| `i8x16.sub(a: v128, b: v128)` | `v128` | `i8x16.sub` |
| `i8x16.min_s(a: v128, b: v128)` | `v128` | `i8x16.min_s` |
| `i8x16.min_u(a: v128, b: v128)` | `v128` | `i8x16.min_u` |
| `i8x16.max_s(a: v128, b: v128)` | `v128` | `i8x16.max_s` |
| `i8x16.max_u(a: v128, b: v128)` | `v128` | `i8x16.max_u` |
| `i16x8.eq(a: v128, b: v128)` | `v128` | `i16x8.eq` |
| `i16x8.ne(a: v128, b: v128)` | `v128` | `i16x8.ne` |
| `i16x8.lt_s(a: v128, b: v128)` | `v128` | `i16x8.lt_s` |
| `i16x8.lt_u(a: v128, b: v128)` | `v128` | `i16x8.lt_u` |
| `i16x8.gt_s(a: v128, b: v128)` | `v128` | `i16x8.gt_s` |
| `i16x8.gt_u(a: v128, b: v128)` | `v128` | `i16x8.gt_u` |
| `i16x8.le_s(a: v128, b: v128)` | `v128` | `i16x8.le_s` |
| `i16x8.le_u(a: v128, b: v128)` | `v128` | `i16x8.le_u` |
| `i16x8.ge_s(a: v128, b: v128)` | `v128` | `i16x8.ge_s` |
| `i16x8.ge_u(a: v128, b: v128)` | `v128` | `i16x8.ge_u` |
| `i16x8.add(a: v128, b: v128)` | `v128` | `i16x8.add` |
| `i16x8.sub(a: v128, b: v128)` | `v128` | `i16x8.sub` |
| `i16x8.min_s(a: v128, b: v128)` | `v128` | `i16x8.min_s` |
| `i16x8.min_u(a: v128, b: v128)` | `v128` | `i16x8.min_u` |
| `i16x8.max_s(a: v128, b: v128)` | `v128` | `i16x8.max_s` |
| `i16x8.max_u(a: v128, b: v128)` | `v128` | `i16x8.max_u` |
| `i32x4.eq(a: v128, b: v128)` | `v128` | `i32x4.eq` |
| `i32x4.ne(a: v128, b: v128)` | `v128` | `i32x4.ne` |
| `i32x4.lt_s(a: v128, b: v128)` | `v128` | `i32x4.lt_s` |
| `i32x4.lt_u(a: v128, b: v128)` | `v128` | `i32x4.lt_u` |
| `i32x4.gt_s(a: v128, b: v128)` | `v128` | `i32x4.gt_s` |
| `i32x4.gt_u(a: v128, b: v128)` | `v128` | `i32x4.gt_u` |
| `i32x4.le_s(a: v128, b: v128)` | `v128` | `i32x4.le_s` |
| `i32x4.le_u(a: v128, b: v128)` | `v128` | `i32x4.le_u` |
| `i32x4.ge_s(a: v128, b: v128)` | `v128` | `i32x4.ge_s` |
| `i32x4.ge_u(a: v128, b: v128)` | `v128` | `i32x4.ge_u` |
| `i32x4.add(a: v128, b: v128)` | `v128` | `i32x4.add` |
| `i32x4.sub(a: v128, b: v128)` | `v128` | `i32x4.sub` |
| `i32x4.min_s(a: v128, b: v128)` | `v128` | `i32x4.min_s` |
| `i32x4.min_u(a: v128, b: v128)` | `v128` | `i32x4.min_u` |
| `i32x4.max_s(a: v128, b: v128)` | `v128` | `i32x4.max_s` |
| `i32x4.max_u(a: v128, b: v128)` | `v128` | `i32x4.max_u` |
| `i64x2.eq(a: v128, b: v128)` | `v128` | `i64x2.eq` |
| `i64x2.ne(a: v128, b: v128)` | `v128` | `i64x2.ne` |
| `i64x2.lt_s(a: v128, b: v128)` | `v128` | `i64x2.lt_s` |
| `i64x2.gt_s(a: v128, b: v128)` | `v128` | `i64x2.gt_s` |
| `i64x2.le_s(a: v128, b: v128)` | `v128` | `i64x2.le_s` |
| `i64x2.ge_s(a: v128, b: v128)` | `v128` | `i64x2.ge_s` |
| `i64x2.add(a: v128, b: v128)` | `v128` | `i64x2.add` |
| `i64x2.sub(a: v128, b: v128)` | `v128` | `i64x2.sub` |
| `i64x2.mul(a: v128, b: v128)` | `v128` | `i64x2.mul` |
| `i16x8.mul(a: v128, b: v128)` | `v128` | `i16x8.mul` |
| `i32x4.mul(a: v128, b: v128)` | `v128` | `i32x4.mul` |
| `i8x16.add_sat_s(a: v128, b: v128)` | `v128` | `i8x16.add_sat_s` |
| `i8x16.add_sat_u(a: v128, b: v128)` | `v128` | `i8x16.add_sat_u` |
| `i8x16.sub_sat_s(a: v128, b: v128)` | `v128` | `i8x16.sub_sat_s` |
| `i8x16.sub_sat_u(a: v128, b: v128)` | `v128` | `i8x16.sub_sat_u` |
| `i8x16.avgr_u(a: v128, b: v128)` | `v128` | `i8x16.avgr_u` |
| `i16x8.add_sat_s(a: v128, b: v128)` | `v128` | `i16x8.add_sat_s` |
| `i16x8.add_sat_u(a: v128, b: v128)` | `v128` | `i16x8.add_sat_u` |
| `i16x8.sub_sat_s(a: v128, b: v128)` | `v128` | `i16x8.sub_sat_s` |
| `i16x8.sub_sat_u(a: v128, b: v128)` | `v128` | `i16x8.sub_sat_u` |
| `i16x8.avgr_u(a: v128, b: v128)` | `v128` | `i16x8.avgr_u` |
| `i8x16.abs(a: v128)` | `v128` | `i8x16.abs` |
| `i8x16.neg(a: v128)` | `v128` | `i8x16.neg` |
| `i16x8.abs(a: v128)` | `v128` | `i16x8.abs` |
| `i16x8.neg(a: v128)` | `v128` | `i16x8.neg` |
| `i32x4.abs(a: v128)` | `v128` | `i32x4.abs` |
| `i32x4.neg(a: v128)` | `v128` | `i32x4.neg` |
| `i64x2.abs(a: v128)` | `v128` | `i64x2.abs` |
| `i64x2.neg(a: v128)` | `v128` | `i64x2.neg` |
| `i8x16.popcnt(a: v128)` | `v128` | `i8x16.popcnt` |
| `i8x16.all_true(a: v128)` | `bool` | `i8x16.all_true` |
| `i16x8.all_true(a: v128)` | `bool` | `i16x8.all_true` |
| `i32x4.all_true(a: v128)` | `bool` | `i32x4.all_true` |
| `i64x2.all_true(a: v128)` | `bool` | `i64x2.all_true` |
| `i8x16.bitmask(a: v128)` | `i32` | `i8x16.bitmask` |
| `i16x8.bitmask(a: v128)` | `i32` | `i16x8.bitmask` |
| `i32x4.bitmask(a: v128)` | `i32` | `i32x4.bitmask` |
| `i64x2.bitmask(a: v128)` | `i32` | `i64x2.bitmask` |
| `i8x16.shl(a: v128, count: i32)` | `v128` | `i8x16.shl` |
| `i8x16.shr_s(a: v128, count: i32)` | `v128` | `i8x16.shr_s` |
| `i8x16.shr_u(a: v128, count: i32)` | `v128` | `i8x16.shr_u` |
| `i16x8.shl(a: v128, count: i32)` | `v128` | `i16x8.shl` |
| `i16x8.shr_s(a: v128, count: i32)` | `v128` | `i16x8.shr_s` |
| `i16x8.shr_u(a: v128, count: i32)` | `v128` | `i16x8.shr_u` |
| `i32x4.shl(a: v128, count: i32)` | `v128` | `i32x4.shl` |
| `i32x4.shr_s(a: v128, count: i32)` | `v128` | `i32x4.shr_s` |
| `i32x4.shr_u(a: v128, count: i32)` | `v128` | `i32x4.shr_u` |
| `i64x2.shl(a: v128, count: i32)` | `v128` | `i64x2.shl` |
| `i64x2.shr_s(a: v128, count: i32)` | `v128` | `i64x2.shr_s` |
| `i64x2.shr_u(a: v128, count: i32)` | `v128` | `i64x2.shr_u` |
| `i8x16.narrow_i16x8_s(a: v128, b: v128)` | `v128` | `i8x16.narrow_i16x8_s` |
| `i8x16.narrow_i16x8_u(a: v128, b: v128)` | `v128` | `i8x16.narrow_i16x8_u` |
| `i16x8.narrow_i32x4_s(a: v128, b: v128)` | `v128` | `i16x8.narrow_i32x4_s` |
| `i16x8.narrow_i32x4_u(a: v128, b: v128)` | `v128` | `i16x8.narrow_i32x4_u` |
| `i16x8.q15mulr_sat_s(a: v128, b: v128)` | `v128` | `i16x8.q15mulr_sat_s` |
| `i16x8.extmul_low_i8x16_s(a: v128, b: v128)` | `v128` | `i16x8.extmul_low_i8x16_s` |
| `i16x8.extmul_high_i8x16_s(a: v128, b: v128)` | `v128` | `i16x8.extmul_high_i8x16_s` |
| `i16x8.extmul_low_i8x16_u(a: v128, b: v128)` | `v128` | `i16x8.extmul_low_i8x16_u` |
| `i16x8.extmul_high_i8x16_u(a: v128, b: v128)` | `v128` | `i16x8.extmul_high_i8x16_u` |
| `i16x8.extend_low_i8x16_s(a: v128)` | `v128` | `i16x8.extend_low_i8x16_s` |
| `i16x8.extend_high_i8x16_s(a: v128)` | `v128` | `i16x8.extend_high_i8x16_s` |
| `i16x8.extend_low_i8x16_u(a: v128)` | `v128` | `i16x8.extend_low_i8x16_u` |
| `i16x8.extend_high_i8x16_u(a: v128)` | `v128` | `i16x8.extend_high_i8x16_u` |
| `i16x8.extadd_pairwise_i8x16_s(a: v128)` | `v128` | `i16x8.extadd_pairwise_i8x16_s` |
| `i16x8.extadd_pairwise_i8x16_u(a: v128)` | `v128` | `i16x8.extadd_pairwise_i8x16_u` |
| `i32x4.dot_i16x8_s(a: v128, b: v128)` | `v128` | `i32x4.dot_i16x8_s` |
| `i32x4.extmul_low_i16x8_s(a: v128, b: v128)` | `v128` | `i32x4.extmul_low_i16x8_s` |
| `i32x4.extmul_high_i16x8_s(a: v128, b: v128)` | `v128` | `i32x4.extmul_high_i16x8_s` |
| `i32x4.extmul_low_i16x8_u(a: v128, b: v128)` | `v128` | `i32x4.extmul_low_i16x8_u` |
| `i32x4.extmul_high_i16x8_u(a: v128, b: v128)` | `v128` | `i32x4.extmul_high_i16x8_u` |
| `i32x4.extend_low_i16x8_s(a: v128)` | `v128` | `i32x4.extend_low_i16x8_s` |
| `i32x4.extend_high_i16x8_s(a: v128)` | `v128` | `i32x4.extend_high_i16x8_s` |
| `i32x4.extend_low_i16x8_u(a: v128)` | `v128` | `i32x4.extend_low_i16x8_u` |
| `i32x4.extend_high_i16x8_u(a: v128)` | `v128` | `i32x4.extend_high_i16x8_u` |
| `i32x4.extadd_pairwise_i16x8_s(a: v128)` | `v128` | `i32x4.extadd_pairwise_i16x8_s` |
| `i32x4.extadd_pairwise_i16x8_u(a: v128)` | `v128` | `i32x4.extadd_pairwise_i16x8_u` |
| `i32x4.trunc_sat_f32x4_s(a: v128)` | `v128` | `i32x4.trunc_sat_f32x4_s` |
| `i32x4.trunc_sat_f32x4_u(a: v128)` | `v128` | `i32x4.trunc_sat_f32x4_u` |
| `i32x4.trunc_sat_f64x2_s_zero(a: v128)` | `v128` | `i32x4.trunc_sat_f64x2_s_zero` |
| `i32x4.trunc_sat_f64x2_u_zero(a: v128)` | `v128` | `i32x4.trunc_sat_f64x2_u_zero` |
| `i64x2.extmul_low_i32x4_s(a: v128, b: v128)` | `v128` | `i64x2.extmul_low_i32x4_s` |
| `i64x2.extmul_high_i32x4_s(a: v128, b: v128)` | `v128` | `i64x2.extmul_high_i32x4_s` |
| `i64x2.extmul_low_i32x4_u(a: v128, b: v128)` | `v128` | `i64x2.extmul_low_i32x4_u` |
| `i64x2.extmul_high_i32x4_u(a: v128, b: v128)` | `v128` | `i64x2.extmul_high_i32x4_u` |
| `i64x2.extend_low_i32x4_s(a: v128)` | `v128` | `i64x2.extend_low_i32x4_s` |
| `i64x2.extend_high_i32x4_s(a: v128)` | `v128` | `i64x2.extend_high_i32x4_s` |
| `i64x2.extend_low_i32x4_u(a: v128)` | `v128` | `i64x2.extend_low_i32x4_u` |
| `i64x2.extend_high_i32x4_u(a: v128)` | `v128` | `i64x2.extend_high_i32x4_u` |
| `f32x4.eq(a: v128, b: v128)` | `v128` | `f32x4.eq` |
| `f32x4.ne(a: v128, b: v128)` | `v128` | `f32x4.ne` |
| `f32x4.lt(a: v128, b: v128)` | `v128` | `f32x4.lt` |
| `f32x4.gt(a: v128, b: v128)` | `v128` | `f32x4.gt` |
| `f32x4.le(a: v128, b: v128)` | `v128` | `f32x4.le` |
| `f32x4.ge(a: v128, b: v128)` | `v128` | `f32x4.ge` |
| `f32x4.add(a: v128, b: v128)` | `v128` | `f32x4.add` |
| `f32x4.sub(a: v128, b: v128)` | `v128` | `f32x4.sub` |
| `f32x4.mul(a: v128, b: v128)` | `v128` | `f32x4.mul` |
| `f32x4.div(a: v128, b: v128)` | `v128` | `f32x4.div` |
| `f32x4.min(a: v128, b: v128)` | `v128` | `f32x4.min` |
| `f32x4.max(a: v128, b: v128)` | `v128` | `f32x4.max` |
| `f32x4.pmin(a: v128, b: v128)` | `v128` | `f32x4.pmin` |
| `f32x4.pmax(a: v128, b: v128)` | `v128` | `f32x4.pmax` |
| `f64x2.eq(a: v128, b: v128)` | `v128` | `f64x2.eq` |
| `f64x2.ne(a: v128, b: v128)` | `v128` | `f64x2.ne` |
| `f64x2.lt(a: v128, b: v128)` | `v128` | `f64x2.lt` |
| `f64x2.gt(a: v128, b: v128)` | `v128` | `f64x2.gt` |
| `f64x2.le(a: v128, b: v128)` | `v128` | `f64x2.le` |
| `f64x2.ge(a: v128, b: v128)` | `v128` | `f64x2.ge` |
| `f64x2.add(a: v128, b: v128)` | `v128` | `f64x2.add` |
| `f64x2.sub(a: v128, b: v128)` | `v128` | `f64x2.sub` |
| `f64x2.mul(a: v128, b: v128)` | `v128` | `f64x2.mul` |
| `f64x2.div(a: v128, b: v128)` | `v128` | `f64x2.div` |
| `f64x2.min(a: v128, b: v128)` | `v128` | `f64x2.min` |
| `f64x2.max(a: v128, b: v128)` | `v128` | `f64x2.max` |
| `f64x2.pmin(a: v128, b: v128)` | `v128` | `f64x2.pmin` |
| `f64x2.pmax(a: v128, b: v128)` | `v128` | `f64x2.pmax` |
| `f32x4.abs(a: v128)` | `v128` | `f32x4.abs` |
| `f32x4.neg(a: v128)` | `v128` | `f32x4.neg` |
| `f32x4.sqrt(a: v128)` | `v128` | `f32x4.sqrt` |
| `f32x4.ceil(a: v128)` | `v128` | `f32x4.ceil` |
| `f32x4.floor(a: v128)` | `v128` | `f32x4.floor` |
| `f32x4.trunc(a: v128)` | `v128` | `f32x4.trunc` |
| `f32x4.nearest(a: v128)` | `v128` | `f32x4.nearest` |
| `f64x2.abs(a: v128)` | `v128` | `f64x2.abs` |
| `f64x2.neg(a: v128)` | `v128` | `f64x2.neg` |
| `f64x2.sqrt(a: v128)` | `v128` | `f64x2.sqrt` |
| `f64x2.ceil(a: v128)` | `v128` | `f64x2.ceil` |
| `f64x2.floor(a: v128)` | `v128` | `f64x2.floor` |
| `f64x2.trunc(a: v128)` | `v128` | `f64x2.trunc` |
| `f64x2.nearest(a: v128)` | `v128` | `f64x2.nearest` |
| `f32x4.convert_i32x4_s(a: v128)` | `v128` | `f32x4.convert_i32x4_s` |
| `f32x4.convert_i32x4_u(a: v128)` | `v128` | `f32x4.convert_i32x4_u` |
| `f32x4.demote_f64x2_zero(a: v128)` | `v128` | `f32x4.demote_f64x2_zero` |
| `f64x2.convert_low_i32x4_s(a: v128)` | `v128` | `f64x2.convert_low_i32x4_s` |
| `f64x2.convert_low_i32x4_u(a: v128)` | `v128` | `f64x2.convert_low_i32x4_u` |
| `f64x2.promote_low_f32x4(a: v128)` | `v128` | `f64x2.promote_low_f32x4` |

## Relaxed SIMD (`--features=relaxedSimd`)

| Call | Result | Instruction |
| --- | --- | --- |
| `i8x16.relaxed_swizzle(a: v128, b: v128)` | `v128` | `i8x16.relaxed_swizzle` |
| `i8x16.relaxed_laneselect(a: v128, b: v128, c: v128)` | `v128` | `i8x16.relaxed_laneselect` |
| `i16x8.relaxed_laneselect(a: v128, b: v128, c: v128)` | `v128` | `i16x8.relaxed_laneselect` |
| `i32x4.relaxed_laneselect(a: v128, b: v128, c: v128)` | `v128` | `i32x4.relaxed_laneselect` |
| `i64x2.relaxed_laneselect(a: v128, b: v128, c: v128)` | `v128` | `i64x2.relaxed_laneselect` |
| `i32x4.relaxed_trunc_f32x4_s(a: v128)` | `v128` | `i32x4.relaxed_trunc_f32x4_s` |
| `i32x4.relaxed_trunc_f32x4_u(a: v128)` | `v128` | `i32x4.relaxed_trunc_f32x4_u` |
| `i32x4.relaxed_trunc_f64x2_s_zero(a: v128)` | `v128` | `i32x4.relaxed_trunc_f64x2_s_zero` |
| `i32x4.relaxed_trunc_f64x2_u_zero(a: v128)` | `v128` | `i32x4.relaxed_trunc_f64x2_u_zero` |
| `f32x4.relaxed_madd(a: v128, b: v128, c: v128)` | `v128` | `f32x4.relaxed_madd` |
| `f32x4.relaxed_nmadd(a: v128, b: v128, c: v128)` | `v128` | `f32x4.relaxed_nmadd` |
| `f64x2.relaxed_madd(a: v128, b: v128, c: v128)` | `v128` | `f64x2.relaxed_madd` |
| `f64x2.relaxed_nmadd(a: v128, b: v128, c: v128)` | `v128` | `f64x2.relaxed_nmadd` |
| `f32x4.relaxed_min(a: v128, b: v128)` | `v128` | `f32x4.relaxed_min` |
| `f32x4.relaxed_max(a: v128, b: v128)` | `v128` | `f32x4.relaxed_max` |
| `f64x2.relaxed_min(a: v128, b: v128)` | `v128` | `f64x2.relaxed_min` |
| `f64x2.relaxed_max(a: v128, b: v128)` | `v128` | `f64x2.relaxed_max` |
| `i16x8.relaxed_q15mulr_s(a: v128, b: v128)` | `v128` | `i16x8.relaxed_q15mulr_s` |
| `i16x8.relaxed_dot_i8x16_i7x16_s(a: v128, b: v128)` | `v128` | `i16x8.relaxed_dot_i8x16_i7x16_s` |
| `i32x4.relaxed_dot_i8x16_i7x16_add_s(a: v128, b: v128, c: v128)` | `v128` | `i32x4.relaxed_dot_i8x16_i7x16_add_s` |
