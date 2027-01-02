//! The instructions for whole numbers, jumps, calls and the stack.

use iced_x86::{Code, ConditionCode, FlowControl, Mnemonic, OpKind, Register};

use super::Step;
use super::memory::Fault;
use super::registers::{BACKWARDS, CARRY, HALF, OVERFLOW, PARITY, RESULT, SIGN, ZERO, mask};

/// A repeated instruction can go on for long. After so many times it is a step of its own.
const MOST_REPEATED: u64 = 4096;

impl Step<'_> {
    pub(super) fn calculate(&mut self) -> Result<(), Fault> {
        if self.instruction.flow_control() != FlowControl::Next {
            return self.go_elsewhere();
        }
        let size = self.size_of(0);
        match self.instruction.mnemonic() {
            Mnemonic::Mov | Mnemonic::Movzx | Mnemonic::Movnti => {
                let value = self.read(1)?;
                self.write(0, value)
            }
            Mnemonic::Movsx | Mnemonic::Movsxd => {
                let value = self.read(1)?;
                self.write(0, extend(value, self.size_of(1)))
            }
            Mnemonic::Lea => {
                let registers = &self.machine.registers;
                let address = self.instruction.virtual_address(1, 0, |register, _, _| {
                    Some(if register.is_segment_register() {
                        0
                    } else {
                        registers.read(register)
                    })
                });
                self.write(0, address.ok_or(Fault::Unknown)?)
            }
            Mnemonic::Xchg => {
                let (a, b) = (self.read(0)?, self.read(1)?);
                // The memory first: if that fails, nothing else may have changed.
                self.write(0, b)?;
                self.write(1, a)
            }
            Mnemonic::Xadd => {
                let (a, b) = (self.read(0)?, self.read(1)?);
                let sum = self.add(a, b, 0, size);
                // The register can also be a part of the address, so the memory comes first. If
                // both are the same register, it gets the sum.
                if self.instruction.op0_kind() == OpKind::Memory {
                    self.write(0, sum)?;
                    return self.write(1, a);
                }
                self.write(1, a)?;
                self.write(0, sum)
            }
            Mnemonic::Cmpxchg => {
                let (old, new) = (self.read(0)?, self.read(1)?);
                let wanted = self.machine.registers.general[0] & mask(size);
                self.subtract(wanted, old, 0, size);
                if wanted == old {
                    return self.write(0, new);
                }
                // The processor writes the old value again, so the place must be writable.
                if self.instruction.op0_kind() == OpKind::Memory {
                    self.write(0, old)?;
                }
                self.write_part(0, old, size);
                Ok(())
            }
            Mnemonic::Cmpxchg8b | Mnemonic::Cmpxchg16b => self.exchange_two(),
            Mnemonic::Add | Mnemonic::Adc => {
                let (a, b) = (self.read(0)?, self.read(1)?);
                let carry = self.carry_for(Mnemonic::Adc);
                let sum = self.add(a, b, carry, size);
                self.write(0, sum)
            }
            Mnemonic::Sub | Mnemonic::Sbb => {
                let (a, b) = (self.read(0)?, self.read(1)?);
                let carry = self.carry_for(Mnemonic::Sbb);
                let rest = self.subtract(a, b, carry, size);
                self.write(0, rest)
            }
            Mnemonic::Cmp => {
                let (a, b) = (self.read(0)?, self.read(1)?);
                self.subtract(a, b, 0, size);
                Ok(())
            }
            Mnemonic::Inc | Mnemonic::Dec => {
                let a = self.read(0)?;
                let carry = self.has(CARRY);
                let result = match self.instruction.mnemonic() {
                    Mnemonic::Inc => self.add(a, 1, 0, size),
                    _ => self.subtract(a, 1, 0, size),
                };
                self.set(CARRY, carry);
                self.write(0, result)
            }
            Mnemonic::Neg => {
                let a = self.read(0)?;
                let result = self.subtract(0, a, 0, size);
                self.write(0, result)
            }
            Mnemonic::Not => {
                let a = self.read(0)?;
                self.write(0, !a)
            }
            Mnemonic::And | Mnemonic::Or | Mnemonic::Xor | Mnemonic::Test => {
                let (a, b) = (self.read(0)?, self.read(1)?);
                let result = match self.instruction.mnemonic() {
                    Mnemonic::Or => a | b,
                    Mnemonic::Xor => a ^ b,
                    _ => a & b,
                };
                self.set_result(result, size);
                match self.instruction.mnemonic() {
                    Mnemonic::Test => Ok(()),
                    _ => self.write(0, result),
                }
            }
            Mnemonic::Mul => self.multiply(false),
            Mnemonic::Imul if self.instruction.op_count() == 1 => self.multiply(true),
            Mnemonic::Imul => {
                let first = self.instruction.op_count() - 2;
                let (a, b) = (self.read(first)?, self.read(first + 1)?);
                let product = signed(a, size) * signed(b, size);
                let fits = product == signed(product as u64, size);
                self.set_result(product as u64, size);
                self.set(CARRY | OVERFLOW, !fits);
                self.write(0, product as u64)
            }
            Mnemonic::Div => self.divide(false),
            Mnemonic::Idiv => self.divide(true),
            Mnemonic::Shl | Mnemonic::Sal | Mnemonic::Shr | Mnemonic::Sar => self.shift(),
            Mnemonic::Rol | Mnemonic::Ror => self.rotate(),
            Mnemonic::Rcl | Mnemonic::Rcr => self.rotate_with_carry(),
            Mnemonic::Shld | Mnemonic::Shrd => self.shift_two(),
            Mnemonic::Bt | Mnemonic::Bts | Mnemonic::Btr | Mnemonic::Btc => self.one_bit(),
            Mnemonic::Bsf | Mnemonic::Bsr => {
                let value = self.read(1)?;
                self.set(ZERO, value == 0);
                if value == 0 {
                    return Ok(());
                }
                let place = match self.instruction.mnemonic() {
                    Mnemonic::Bsf => value.trailing_zeros(),
                    _ => 63 - value.leading_zeros(),
                };
                self.write(0, place.into())
            }
            Mnemonic::Tzcnt | Mnemonic::Lzcnt => {
                let value = self.read(1)?;
                let bits = size as u32 * 8;
                let count = match self.instruction.mnemonic() {
                    Mnemonic::Tzcnt => value.trailing_zeros().min(bits),
                    _ => value.leading_zeros() - (64 - bits),
                };
                self.set(CARRY, value == 0);
                self.set(ZERO, count == 0);
                self.write(0, count.into())
            }
            Mnemonic::Popcnt => {
                let value = self.read(1)?;
                self.set(RESULT, false);
                self.set(ZERO, value == 0);
                self.write(0, value.count_ones().into())
            }
            Mnemonic::Bswap => {
                let value = self.read(0)?;
                match size {
                    8 => self.write(0, value.swap_bytes()),
                    4 => self.write(0, (value as u32).swap_bytes().into()),
                    _ => Err(Fault::Unknown),
                }
            }
            Mnemonic::Movbe => {
                let value = self.read(1)?;
                self.write(0, value.swap_bytes() >> (64 - size * 8))
            }
            Mnemonic::Cbw => self.extend_part(1),
            Mnemonic::Cwde => self.extend_part(2),
            Mnemonic::Cdqe => self.extend_part(4),
            Mnemonic::Cwd => self.spread_sign(2),
            Mnemonic::Cdq => self.spread_sign(4),
            Mnemonic::Cqo => self.spread_sign(8),
            Mnemonic::Push => {
                let value = self.read(0)?;
                let size = self.instruction.stack_pointer_increment().unsigned_abs() as usize;
                self.push(value, size)
            }
            Mnemonic::Pop => {
                let size = self.instruction.stack_pointer_increment().unsigned_abs() as usize;
                let value = self.pop(size)?;
                self.write(0, value)
            }
            Mnemonic::Pushfq => self.push(self.machine.registers.flags | 0x202, 8),
            Mnemonic::Pushfd => self.push(self.machine.registers.flags | 0x202, 4),
            Mnemonic::Popfq | Mnemonic::Popfd => {
                let size = if self.instruction.mnemonic() == Mnemonic::Popfq {
                    8
                } else {
                    4
                };
                self.machine.registers.flags = self.pop(size)? & (RESULT | BACKWARDS);
                Ok(())
            }
            Mnemonic::Pushad => {
                let values = self.machine.registers.general;
                values[..8]
                    .iter()
                    .try_for_each(|&value| self.push(value, 4))
            }
            Mnemonic::Popad => {
                for place in (0..8).rev() {
                    let value = self.pop(4)?;
                    // The stack itself is left out.
                    if place != 4 {
                        self.machine.registers.general[place] = value;
                    }
                }
                Ok(())
            }
            Mnemonic::Leave if self.instruction.code() != Code::Leavew => {
                let size = self.machine.size();
                let frame = self.machine.registers.general[5];
                self.machine.registers.set_stack(frame, size);
                self.machine.registers.general[5] = self.pop(size)?;
                Ok(())
            }
            Mnemonic::Movsb
            | Mnemonic::Movsw
            | Mnemonic::Movsq
            | Mnemonic::Stosb
            | Mnemonic::Stosw
            | Mnemonic::Stosd
            | Mnemonic::Stosq
            | Mnemonic::Lodsb
            | Mnemonic::Lodsw
            | Mnemonic::Lodsd
            | Mnemonic::Lodsq
            | Mnemonic::Scasb
            | Mnemonic::Scasw
            | Mnemonic::Scasd
            | Mnemonic::Scasq
            | Mnemonic::Cmpsb
            | Mnemonic::Cmpsw
            | Mnemonic::Cmpsq => self.go_through_memory(),
            // The same names are used for decimal numbers.
            Mnemonic::Movsd | Mnemonic::Cmpsd if !self.uses_decimals() => self.go_through_memory(),
            Mnemonic::Cld => self.just_set(BACKWARDS, false),
            Mnemonic::Std => self.just_set(BACKWARDS, true),
            Mnemonic::Clc => self.just_set(CARRY, false),
            Mnemonic::Stc => self.just_set(CARRY, true),
            Mnemonic::Cmc => self.just_set(CARRY, !self.has(CARRY)),
            Mnemonic::Lahf => {
                let flags = self.machine.registers.flags & (RESULT & !OVERFLOW) | 2;
                self.machine.registers.write(Register::AH, flags);
                Ok(())
            }
            Mnemonic::Sahf => {
                let flags = self.machine.registers.read(Register::AH);
                for flag in [CARRY, PARITY, HALF, ZERO, SIGN] {
                    self.set(flag, flags & flag != 0);
                }
                Ok(())
            }
            Mnemonic::Cpuid => self.describe_processor(),
            Mnemonic::Rdtsc => {
                let steps = self.machine.steps;
                self.write_part(0, steps, 4);
                self.write_part(2, steps >> 32, 4);
                Ok(())
            }
            Mnemonic::Nop
            | Mnemonic::Endbr64
            | Mnemonic::Endbr32
            | Mnemonic::Pause
            | Mnemonic::Lfence
            | Mnemonic::Mfence
            | Mnemonic::Sfence
            | Mnemonic::Prefetchnta
            | Mnemonic::Prefetcht0
            | Mnemonic::Prefetcht1
            | Mnemonic::Prefetcht2
            | Mnemonic::Prefetchw => Ok(()),
            _ => match self.instruction.condition_code() {
                ConditionCode::None => self.calculate_decimals(),
                // `setcc` has one operand and `cmovcc` two.
                condition if self.instruction.op_count() == 1 => {
                    let is_true = self.is_true(condition);
                    self.write(0, is_true.into())
                }
                condition if self.size_of(0) <= 8 && !self.uses_decimals() => {
                    // The memory is read in any case, and the upper half cleared too.
                    let (old, new) = (self.read(0)?, self.read(1)?);
                    let is_true = self.is_true(condition);
                    self.write(0, if is_true { new } else { old })
                }
                _ => Err(Fault::Unknown),
            },
        }
    }

    /// Jumps, calls and everything else that does not just go on.
    fn go_elsewhere(&mut self) -> Result<(), Fault> {
        let size = self.machine.size();
        let target = self.instruction.near_branch_target();
        match self.instruction.flow_control() {
            FlowControl::UnconditionalBranch => self.jump(target),
            FlowControl::ConditionalBranch => {
                if self.jumps()? {
                    self.jump(target)?;
                }
                Ok(())
            }
            FlowControl::IndirectBranch if self.size_of(0) == size => {
                let target = self.read(0)?;
                self.jump(target)
            }
            FlowControl::Call => self.call(target),
            FlowControl::IndirectCall if self.size_of(0) == size => {
                let target = self.read(0)?;
                self.call(target)
            }
            FlowControl::Return if matches!(self.instruction.mnemonic(), Mnemonic::Ret) => {
                let whole = self.instruction.stack_pointer_increment() as u64;
                let stack = self.machine.registers.stack();
                let target = self.pop(size)?;
                self.machine
                    .registers
                    .set_stack(stack.wrapping_add(whole), size);
                self.machine.depth -= 1;
                self.jump(target)
            }
            FlowControl::Interrupt => Err(match self.instruction.mnemonic() {
                Mnemonic::Int3 => Fault::Interrupt { number: 3 },
                Mnemonic::Int1 => Fault::Interrupt { number: 1 },
                // This is how Windows lets a program end at once.
                Mnemonic::Int if self.instruction.immediate8() == 0x29 => Fault::Exception,
                Mnemonic::Int => Fault::Interrupt {
                    number: self.instruction.immediate8(),
                },
                _ => Fault::Unknown,
            }),
            FlowControl::Exception => Err(Fault::Exception),
            _ => Err(Fault::Unknown),
        }
    }

    fn call(&mut self, target: u64) -> Result<(), Fault> {
        self.push(self.machine.registers.next, self.machine.size())?;
        self.machine.depth += 1;
        self.jump(target)
    }

    fn jump(&mut self, target: u64) -> Result<(), Fault> {
        self.machine.registers.next = self.machine.cut(target);
        Ok(())
    }

    /// The condition of a jump, also of those that count in `rcx`.
    fn jumps(&mut self) -> Result<bool, Fault> {
        let size = match self.instruction.mnemonic() {
            Mnemonic::Jcxz => 2,
            Mnemonic::Jecxz => 4,
            Mnemonic::Jrcxz => 8,
            Mnemonic::Loop | Mnemonic::Loope | Mnemonic::Loopne => self.machine.size(),
            _ => return Ok(self.is_true(self.instruction.condition_code())),
        };
        let count = self.machine.registers.general[1] & mask(size);
        if matches!(
            self.instruction.mnemonic(),
            Mnemonic::Jcxz | Mnemonic::Jecxz | Mnemonic::Jrcxz
        ) {
            return Ok(count == 0);
        }
        // With a prefix it counts in a smaller register, which no compiler does.
        if self.instruction.op0_kind() == OpKind::NearBranch16 {
            return Err(Fault::Unknown);
        }
        let count = count.wrapping_sub(1) & mask(size);
        self.machine.registers.general[1] = count;
        Ok(count != 0
            && match self.instruction.mnemonic() {
                Mnemonic::Loope => self.has(ZERO),
                Mnemonic::Loopne => !self.has(ZERO),
                _ => true,
            })
    }

    fn is_true(&self, condition: ConditionCode) -> bool {
        let has = |flag| self.has(flag);
        match condition {
            ConditionCode::o => has(OVERFLOW),
            ConditionCode::no => !has(OVERFLOW),
            ConditionCode::b => has(CARRY),
            ConditionCode::ae => !has(CARRY),
            ConditionCode::e => has(ZERO),
            ConditionCode::ne => !has(ZERO),
            ConditionCode::be => has(CARRY) || has(ZERO),
            ConditionCode::a => !has(CARRY) && !has(ZERO),
            ConditionCode::s => has(SIGN),
            ConditionCode::ns => !has(SIGN),
            ConditionCode::p => has(PARITY),
            ConditionCode::np => !has(PARITY),
            ConditionCode::l => has(SIGN) != has(OVERFLOW),
            ConditionCode::ge => has(SIGN) == has(OVERFLOW),
            ConditionCode::le => has(ZERO) || has(SIGN) != has(OVERFLOW),
            ConditionCode::g => !has(ZERO) && has(SIGN) == has(OVERFLOW),
            ConditionCode::None => false,
        }
    }

    pub(super) fn has(&self, flag: u64) -> bool {
        self.machine.registers.has(flag)
    }

    pub(super) fn set(&mut self, flag: u64, is_on: bool) {
        self.machine.registers.set(flag, is_on);
    }

    fn just_set(&mut self, flag: u64, is_on: bool) -> Result<(), Fault> {
        self.set(flag, is_on);
        Ok(())
    }

    /// 1 if this is the instruction that also adds what was left over before.
    fn carry_for(&self, with: Mnemonic) -> u64 {
        (self.instruction.mnemonic() == with && self.has(CARRY)).into()
    }

    pub(super) fn size_of(&self, operand: u32) -> usize {
        match self.instruction.try_op_kind(operand) {
            Ok(OpKind::Register) => self.instruction.op_register(operand).size(),
            Ok(OpKind::Memory) => self.instruction.memory_size().size(),
            _ => self.machine.size(),
        }
    }

    pub(super) fn address_of(&self, operand: u32) -> Result<u64, Fault> {
        let registers = &self.machine.registers;
        let address = self
            .instruction
            .virtual_address(operand, 0, |register, _, _| {
                Some(match register {
                    Register::GS if !self.machine.has_thread_in_fs() => registers.thread,
                    Register::FS if self.machine.has_thread_in_fs() => registers.thread,
                    register if register.is_segment_register() => 0,
                    register => registers.read(register),
                })
            });
        Ok(self.machine.cut(address.ok_or(Fault::Unknown)?))
    }

    pub(super) fn read(&mut self, operand: u32) -> Result<u64, Fault> {
        match self.instruction.op_kind(operand) {
            OpKind::Register => {
                let register = self.instruction.op_register(operand);
                if register.is_segment_register() {
                    return Ok(self.segment(register));
                }
                match register.is_gpr() {
                    true => Ok(self.machine.registers.read(register)),
                    false => Err(Fault::Unknown),
                }
            }
            OpKind::Memory => {
                let address = self.address_of(operand)?;
                let size = self.size_of(operand);
                if !matches!(size, 1 | 2 | 4 | 8) {
                    return Err(Fault::Unknown);
                }
                self.machine.read_number(self.program, address, size)
            }
            _ => {
                let value = self
                    .instruction
                    .try_immediate(operand)
                    .map_err(|_| Fault::Unknown)?;
                let first = match self.instruction.op0_kind() {
                    OpKind::Register | OpKind::Memory => self.size_of(0),
                    _ => 8,
                };
                Ok(value & mask(first))
            }
        }
    }

    /// The numbers that Windows gives to these old registers.
    fn segment(&self, register: Register) -> u64 {
        match register {
            Register::CS if self.machine.size() == 8 => 0x33,
            Register::CS => 0x23,
            Register::FS => 0x53,
            _ => 0x2B,
        }
    }

    pub(super) fn write(&mut self, operand: u32, value: u64) -> Result<(), Fault> {
        match self.instruction.op_kind(operand) {
            OpKind::Register => {
                let register = self.instruction.op_register(operand);
                if !register.is_gpr() {
                    return Err(Fault::Unknown);
                }
                self.machine.registers.write(register, value);
                Ok(())
            }
            OpKind::Memory => {
                let address = self.address_of(operand)?;
                let size = self.size_of(operand);
                let bytes = value.to_le_bytes();
                let bytes = bytes.get(..size).ok_or(Fault::Unknown)?;
                self.machine.memory.write(self.program, address, bytes)
            }
            _ => Err(Fault::Unknown),
        }
    }

    /// The lower part of a register that the instruction uses without naming it.
    fn write_part(&mut self, place: usize, value: u64, size: usize) {
        let old = &mut self.machine.registers.general[place];
        *old = match size {
            4 | 8 => value & mask(size),
            _ => *old & !mask(size) | value & mask(size),
        };
    }

    fn part(&self, place: usize, size: usize) -> u64 {
        self.machine.registers.general[place] & mask(size)
    }

    fn push(&mut self, value: u64, size: usize) -> Result<(), Fault> {
        let whole = self.machine.size();
        let stack = self
            .machine
            .cut(self.machine.registers.stack().wrapping_sub(size as u64));
        let bytes = value.to_le_bytes();
        let bytes = bytes.get(..size).ok_or(Fault::Unknown)?;
        self.machine.memory.write(self.program, stack, bytes)?;
        self.machine.registers.set_stack(stack, whole);
        Ok(())
    }

    fn pop(&mut self, size: usize) -> Result<u64, Fault> {
        let whole = self.machine.size();
        if size > 8 {
            return Err(Fault::Unknown);
        }
        let stack = self.machine.registers.stack();
        let value = self.machine.read_number(self.program, stack, size)?;
        self.machine
            .registers
            .set_stack(stack.wrapping_add(size as u64), whole);
        Ok(value)
    }

    /// What a result says about itself. Nothing is left over.
    fn set_result(&mut self, value: u64, size: usize) {
        let value = value & mask(size);
        self.set(CARRY | OVERFLOW | HALF, false);
        self.set(ZERO, value == 0);
        self.set(SIGN, top_bit(value, size));
        self.set(PARITY, (value as u8).count_ones().is_multiple_of(2));
    }

    fn add(&mut self, a: u64, b: u64, carry: u64, size: usize) -> u64 {
        let (a, b) = (a & mask(size), b & mask(size));
        let sum = u128::from(a) + u128::from(b) + u128::from(carry);
        let result = sum as u64 & mask(size);
        self.set_result(result, size);
        self.set(CARRY, sum > mask(size).into());
        self.set(HALF, (a ^ b ^ result) & 0x10 != 0);
        self.set(OVERFLOW, top_bit((a ^ result) & (b ^ result), size));
        result
    }

    fn subtract(&mut self, a: u64, b: u64, carry: u64, size: usize) -> u64 {
        let (a, b) = (a & mask(size), b & mask(size));
        let result = a.wrapping_sub(b).wrapping_sub(carry) & mask(size);
        self.set_result(result, size);
        self.set(CARRY, u128::from(a) < u128::from(b) + u128::from(carry));
        self.set(HALF, (a ^ b ^ result) & 0x10 != 0);
        self.set(OVERFLOW, top_bit((a ^ b) & (a ^ result), size));
        result
    }

    /// The result has twice the size. Its upper half goes to `rdx`, or for bytes to `ah`.
    fn multiply(&mut self, is_signed: bool) -> Result<(), Fault> {
        let size = self.size_of(0);
        let (a, b) = (self.part(0, size), self.read(0)?);
        let product = match is_signed {
            true => (signed(a, size) * signed(b, size)) as u128,
            false => u128::from(a) * u128::from(b),
        };
        let low = product as u64 & mask(size);
        let high = (product >> (size * 8)) as u64 & mask(size);
        let fits = match is_signed {
            true => signed(low, size) as u128 == product,
            false => high == 0,
        };
        self.set_result(low, size);
        self.set(CARRY | OVERFLOW, !fits);
        self.write_pair(low, high, size);
        Ok(())
    }

    fn write_pair(&mut self, low: u64, high: u64, size: usize) {
        if size == 1 {
            self.write_part(0, high << 8 | low & 0xFF, 2);
        } else {
            self.write_part(0, low, size);
            self.write_part(2, high, size);
        }
    }

    fn divide(&mut self, is_signed: bool) -> Result<(), Fault> {
        let size = self.size_of(0);
        let by = self.read(0)?;
        let whole = match size {
            1 => self.part(0, 2).into(),
            _ => u128::from(self.part(2, size)) << (size * 8) | u128::from(self.part(0, size)),
        };
        if by == 0 {
            return Err(Fault::Division);
        }
        let (result, rest) = if is_signed {
            // The sign is in the highest bit of both halves together.
            let unused = 128 - size as u32 * 16;
            let whole = (whole << unused) as i128 >> unused;
            let by = signed(by, size);
            let result = whole.checked_div(by).ok_or(Fault::Division)?;
            if result != signed(result as u64, size) {
                return Err(Fault::Division);
            }
            (result as u64, (whole % by) as u64)
        } else {
            let result = whole / u128::from(by);
            if result > mask(size).into() {
                return Err(Fault::Division);
            }
            (result as u64, (whole % u128::from(by)) as u64)
        };
        self.write_pair(result & mask(size), rest & mask(size), size);
        Ok(())
    }

    /// By how many bits. The processor looks only at the lowest 5 or 6 bits of the number.
    fn distance(&mut self, operand: u32, size: usize) -> Result<u32, Fault> {
        let count = self.read(operand)?;
        Ok(count as u32 & if size == 8 { 63 } else { 31 })
    }

    fn shift(&mut self) -> Result<(), Fault> {
        let size = self.size_of(0);
        let bits = size as u32 * 8;
        let count = self.distance(1, size)?;
        let value = self.read(0)?;
        if count == 0 {
            return self.write(0, value);
        }
        let (result, last, overflow) = match self.instruction.mnemonic() {
            Mnemonic::Shr => {
                let last = value >> (count - 1) & 1 != 0;
                (value >> count, last, top_bit(value, size))
            }
            Mnemonic::Sar => {
                let value = signed(value, size);
                (
                    (value >> count) as u64,
                    value >> (count - 1) & 1 != 0,
                    false,
                )
            }
            _ => {
                let wide = u128::from(value) << count;
                let last = wide >> bits & 1 != 0;
                (wide as u64, last, last != top_bit(wide as u64, size))
            }
        };
        self.set_result(result, size);
        self.set(CARRY, last);
        self.set(OVERFLOW, overflow);
        self.write(0, result)
    }

    fn rotate(&mut self) -> Result<(), Fault> {
        let size = self.size_of(0);
        let bits = size as u32 * 8;
        let count = self.distance(1, size)?;
        let value = self.read(0)?;
        if count == 0 {
            return self.write(0, value);
        }
        let is_left = self.instruction.mnemonic() == Mnemonic::Rol;
        let count = if is_left {
            count % bits
        } else {
            (bits - count % bits) % bits
        };
        let result = match count {
            0 => value,
            count => (value << count | value >> (bits - count)) & mask(size),
        };
        let top = top_bit(result, size);
        let (carry, overflow) = match is_left {
            true => (result & 1 != 0, top != (result & 1 != 0)),
            false => (top, top != top_bit(result << 1, size)),
        };
        self.set(CARRY, carry);
        self.set(OVERFLOW, overflow);
        self.write(0, result)
    }

    fn rotate_with_carry(&mut self) -> Result<(), Fault> {
        let size = self.size_of(0);
        let count = self.distance(1, size)? % (size as u32 * 8 + 1);
        let mut value = self.read(0)?;
        if count == 0 {
            return self.write(0, value);
        }
        let is_left = self.instruction.mnemonic() == Mnemonic::Rcl;
        let top = size * 8 - 1;
        for _ in 0..count {
            let carry = u64::from(self.has(CARRY));
            if is_left {
                self.set(CARRY, top_bit(value, size));
                value = (value << 1 | carry) & mask(size);
            } else {
                self.set(CARRY, value & 1 != 0);
                value = value >> 1 | carry << top;
            }
        }
        let overflow = match is_left {
            true => top_bit(value, size) != self.has(CARRY),
            false => top_bit(value, size) != top_bit(value << 1, size),
        };
        self.set(OVERFLOW, overflow);
        self.write(0, value)
    }

    /// Shifts, and fills the free place from another register.
    fn shift_two(&mut self) -> Result<(), Fault> {
        let size = self.size_of(0);
        let bits = size as u32 * 8;
        let count = self.distance(2, size)?;
        let (value, other) = (self.read(0)?, self.read(1)?);
        if count == 0 {
            return self.write(0, value);
        }
        if count > bits {
            // The processor promises nothing about this.
            return Err(Fault::Unknown);
        }
        let (result, last) = match self.instruction.mnemonic() {
            Mnemonic::Shld => {
                let both = u128::from(value) << bits | u128::from(other);
                let moved = both << count;
                ((moved >> bits) as u64, value >> (bits - count) & 1 != 0)
            }
            _ => {
                let both = u128::from(other) << bits | u128::from(value);
                ((both >> count) as u64, value >> (count - 1) & 1 != 0)
            }
        };
        self.set_result(result, size);
        self.set(CARRY, last);
        self.set(OVERFLOW, top_bit(result ^ value, size));
        self.write(0, result)
    }

    /// Asks for one bit, and perhaps changes it.
    fn one_bit(&mut self) -> Result<(), Fault> {
        let size = self.size_of(0);
        let bits = size as i64 * 8;
        let place = self.read(1)?;
        let inside = place & (bits as u64 - 1);
        // With a register, the bit can be far away from the address.
        let address = match (self.instruction.op0_kind(), self.instruction.op1_kind()) {
            (OpKind::Memory, OpKind::Register) => {
                let distance = (signed(place, size) as i64).div_euclid(bits) * size as i64;
                Some(
                    self.machine
                        .cut(self.address_of(0)?.wrapping_add_signed(distance)),
                )
            }
            (OpKind::Memory, _) => Some(self.address_of(0)?),
            _ => None,
        };
        let value = match address {
            Some(address) => self.machine.read_number(self.program, address, size)?,
            None => self.read(0)?,
        };
        self.set(CARRY, value >> inside & 1 != 0);
        let result = match self.instruction.mnemonic() {
            Mnemonic::Bts => value | 1 << inside,
            Mnemonic::Btr => value & !(1 << inside),
            Mnemonic::Btc => value ^ 1 << inside,
            _ => return Ok(()),
        };
        match address {
            Some(address) => {
                let bytes = result.to_le_bytes();
                self.machine
                    .memory
                    .write(self.program, address, &bytes[..size])
            }
            None => self.write(0, result),
        }
    }

    /// `al` to `ax`, `ax` to `eax`, or `eax` to `rax`.
    fn extend_part(&mut self, size: usize) -> Result<(), Fault> {
        let value = extend(self.part(0, size), size);
        self.write_part(0, value, size * 2);
        Ok(())
    }

    /// Fills `rdx` with the sign of `rax`.
    fn spread_sign(&mut self, size: usize) -> Result<(), Fault> {
        let is_negative = top_bit(self.part(0, size), size);
        self.write_part(2, if is_negative { u64::MAX } else { 0 }, size);
        Ok(())
    }

    fn exchange_two(&mut self) -> Result<(), Fault> {
        let size = self.size_of(0) / 2;
        let address = self.address_of(0)?;
        if size == 8 && !address.is_multiple_of(16) {
            return Err(Fault::Alignment { address });
        }
        let second = self.machine.cut(address.wrapping_add(size as u64));
        let low = self.machine.read_number(self.program, address, size)?;
        let high = self.machine.read_number(self.program, second, size)?;
        let is_same = low == self.part(0, size) && high == self.part(2, size);
        let (new_low, new_high) = match is_same {
            true => (self.part(3, size), self.part(1, size)),
            false => (low, high),
        };
        self.machine
            .memory
            .write(self.program, address, &new_low.to_le_bytes()[..size])?;
        self.machine
            .memory
            .write(self.program, second, &new_high.to_le_bytes()[..size])?;
        self.set(ZERO, is_same);
        if !is_same {
            self.write_part(0, low, size);
            self.write_part(2, high, size);
        }
        Ok(())
    }

    /// Copies, fills, compares or searches memory, once or `rcx` times.
    fn go_through_memory(&mut self) -> Result<(), Fault> {
        let mnemonic = self.instruction.mnemonic();
        let size = self.instruction.memory_size().size();
        let is_repeated = self.instruction.has_rep_prefix() || self.instruction.has_repne_prefix();
        let kinds = [self.instruction.op0_kind(), self.instruction.op1_kind()];
        let is_short = |kind| matches!(kind, OpKind::MemorySegESI | OpKind::MemoryESEDI);
        let whole = match self.machine.size() {
            8 if !kinds.into_iter().any(is_short) => 8,
            4 if kinds.into_iter().any(is_short) => 4,
            _ => return Err(Fault::Unknown),
        };
        let compares = matches!(
            mnemonic,
            Mnemonic::Cmpsb
                | Mnemonic::Cmpsw
                | Mnemonic::Cmpsd
                | Mnemonic::Cmpsq
                | Mnemonic::Scasb
                | Mnemonic::Scasw
                | Mnemonic::Scasd
                | Mnemonic::Scasq
        );
        let by = if self.has(BACKWARDS) {
            -(size as i64)
        } else {
            size as i64
        };
        for _ in 0..if is_repeated { MOST_REPEATED } else { 1 } {
            if is_repeated && self.part(1, whole) == 0 {
                return Ok(());
            }
            // Operands in memory, as the decoder names them: 0 is the target, 1 the source.
            let [first, second] = [0, 1].map(|operand| match self.instruction.op_kind(operand) {
                OpKind::Register => None,
                _ => Some(self.address_of(operand)),
            });
            let get = |step: &mut Self, place: Option<Result<u64, Fault>>| match place {
                Some(address) => step.machine.read_number(step.program, address?, size),
                None => Ok(step.part(0, size)),
            };
            if compares {
                let (a, b) = (get(self, first)?, get(self, second)?);
                self.subtract(a, b, 0, size);
            } else {
                let value = get(self, second)?;
                match first {
                    Some(address) => {
                        let bytes = value.to_le_bytes();
                        self.machine
                            .memory
                            .write(self.program, address?, &bytes[..size])?;
                    }
                    None => self.write_part(0, value, size),
                }
            }
            for kind in kinds {
                let place = match kind {
                    OpKind::MemorySegRSI | OpKind::MemorySegESI => 6,
                    OpKind::MemoryESRDI | OpKind::MemoryESEDI => 7,
                    _ => continue,
                };
                let value = self.machine.registers.general[place].wrapping_add_signed(by);
                self.write_part(place, value, whole);
            }
            if !is_repeated {
                return Ok(());
            }
            self.write_part(1, self.part(1, whole).wrapping_sub(1), whole);
            // `repe` stops at a difference, `repne` at the first that is the same.
            if compares && self.has(ZERO) == self.instruction.has_repne_prefix() {
                return Ok(());
            }
        }
        if self.part(1, whole) != 0 {
            // Goes on with the next step.
            self.machine.registers.next = self.instruction.ip();
        }
        Ok(())
    }

    /// A processor that can do just what the emulator can.
    fn describe_processor(&mut self) -> Result<(), Fault> {
        const ABILITIES: u64 =
            1 | 1 << 4 | 1 << 8 | 1 << 15 | 1 << 23 | 1 << 24 | 1 << 25 | 1 << 26;
        let answer: [u64; 4] = match self.part(0, 4) {
            0 => [1, 0x756E_6547, 0x6C65_746E, 0x4965_6E69],
            1 => [0x0006_06A0, 0, 0, ABILITIES],
            0x8000_0000 => [0x8000_0001, 0, 0, 0],
            _ => [0; 4],
        };
        // `rax`, `rbx`, `rcx` and `rdx`.
        for (place, value) in [0, 3, 1, 2].into_iter().zip(answer) {
            self.write_part(place, value, 4);
        }
        Ok(())
    }

    /// An operand is one of the registers for decimal numbers.
    fn uses_decimals(&self) -> bool {
        let operands = 0..self.instruction.op_count();
        operands.into_iter().any(|operand| {
            self.instruction.op_kind(operand) == OpKind::Register
                && self.instruction.op_register(operand).is_xmm()
        })
    }
}

fn top_bit(value: u64, size: usize) -> bool {
    value >> (size * 8 - 1) & 1 != 0
}

/// The number with its sign, if the highest bit is one.
fn signed(value: u64, size: usize) -> i128 {
    extend(value, size) as i64 as i128
}

fn extend(value: u64, size: usize) -> u64 {
    let unused = 64 - size as u32 * 8;
    ((value << unused) as i64 >> unused) as u64
}
