//! Simulador de la máquina TM (equivalente a tm.c de Louden).
//!
//! Lee el texto de un archivo .tm, carga las instrucciones en la memoria de
//! instrucciones y las ejecuta paso a paso.
//!
//! Diferencias con la TM original, necesarias para el lenguaje C--:
//! - Registros y memoria de datos guardan números reales (`f64`), porque C--
//!   tiene variables `float`. LDC admite constantes reales.
//! - DIVI (RR): división entera, reg(r) = trunc(reg(s) / reg(t)).
//! - OUTC (RR): escribe el carácter cuyo código está en reg(r) (cadenas de cout).
//! - OUT escribe el número sin salto de línea; el salto lo emite OUTC 10.
//! - IN no bloquea la interfaz: si no hay dato disponible la ejecución se
//!   pausa (`StepResult::NeedInput`) hasta que se proporciona uno.

use std::collections::{HashMap, VecDeque};

pub const IADDR_SIZE: usize = 4096;
pub const DADDR_SIZE: usize = 1024;
pub const NO_REGS: usize = 8;
pub const PC_REG: usize = 7;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OpCode {
    // RR
    Halt,
    In,
    Out,
    Outc,
    Add,
    Sub,
    Mul,
    Div,
    Divi,
    // RM
    Ld,
    St,
    // RA
    Lda,
    Ldc,
    Jlt,
    Jle,
    Jgt,
    Jge,
    Jeq,
    Jne,
}

#[derive(PartialEq)]
enum OpClass {
    RR,
    RM,
    RA,
}

impl OpCode {
    fn parse(word: &str) -> Option<OpCode> {
        Some(match word.to_ascii_uppercase().as_str() {
            "HALT" => OpCode::Halt,
            "IN" => OpCode::In,
            "OUT" => OpCode::Out,
            "OUTC" => OpCode::Outc,
            "ADD" => OpCode::Add,
            "SUB" => OpCode::Sub,
            "MUL" => OpCode::Mul,
            "DIV" => OpCode::Div,
            "DIVI" => OpCode::Divi,
            "LD" => OpCode::Ld,
            "ST" => OpCode::St,
            "LDA" => OpCode::Lda,
            "LDC" => OpCode::Ldc,
            "JLT" => OpCode::Jlt,
            "JLE" => OpCode::Jle,
            "JGT" => OpCode::Jgt,
            "JGE" => OpCode::Jge,
            "JEQ" => OpCode::Jeq,
            "JNE" => OpCode::Jne,
            _ => return None,
        })
    }

    fn class(self) -> OpClass {
        match self {
            OpCode::Halt
            | OpCode::In
            | OpCode::Out
            | OpCode::Outc
            | OpCode::Add
            | OpCode::Sub
            | OpCode::Mul
            | OpCode::Div
            | OpCode::Divi => OpClass::RR,
            OpCode::Ld | OpCode::St => OpClass::RM,
            _ => OpClass::RA,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            OpCode::Halt => "HALT",
            OpCode::In => "IN",
            OpCode::Out => "OUT",
            OpCode::Outc => "OUTC",
            OpCode::Add => "ADD",
            OpCode::Sub => "SUB",
            OpCode::Mul => "MUL",
            OpCode::Div => "DIV",
            OpCode::Divi => "DIVI",
            OpCode::Ld => "LD",
            OpCode::St => "ST",
            OpCode::Lda => "LDA",
            OpCode::Ldc => "LDC",
            OpCode::Jlt => "JLT",
            OpCode::Jle => "JLE",
            OpCode::Jgt => "JGT",
            OpCode::Jge => "JGE",
            OpCode::Jeq => "JEQ",
            OpCode::Jne => "JNE",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Instruction {
    pub op: OpCode,
    pub arg1: i32,
    pub arg2: f64,
    pub arg3: i32,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum StepResult {
    Okay,
    Halt,
    NeedInput,
    ImemErr,
    DmemErr,
    ZeroDivide,
    StepLimit,
}

impl StepResult {
    pub fn describe(self) -> &'static str {
        match self {
            StepResult::Okay => "Correcto",
            StepResult::Halt => "Ejecucion finalizada (HALT)",
            StepResult::NeedInput => "Esperando dato de entrada (IN)",
            StepResult::ImemErr => "Error: memoria de instrucciones",
            StepResult::DmemErr => "Error: memoria de datos",
            StepResult::ZeroDivide => "Error: division entre cero",
            StepResult::StepLimit => "Detenido: limite de pasos alcanzado (posible ciclo infinito)",
        }
    }
}

pub struct TmMachine {
    pub i_mem: Vec<Instruction>,
    pub d_mem: Vec<f64>,
    pub reg: [f64; NO_REGS],
    pub instruction_count: usize,
    pub steps: u64,
    input: VecDeque<f64>,
    output: String,
    /// Descripción del efecto de la última instrucción ejecutada (traza).
    pub last_effect: String,
    /// Nombre de variable por dirección de dMem, para explicar la traza.
    pub var_names: HashMap<usize, String>,
    /// Dirección más baja escrita como temporal (relativa a mp, hacia atrás).
    pub temp_floor: Option<usize>,
}

impl TmMachine {
    /// readInstructions: carga el programa desde el texto de un archivo .tm.
    pub fn load(program: &str) -> Result<Self, String> {
        let halt = Instruction {
            op: OpCode::Halt,
            arg1: 0,
            arg2: 0.0,
            arg3: 0,
        };
        let mut i_mem = vec![halt; IADDR_SIZE];
        let mut d_mem = vec![0.0; DADDR_SIZE];
        d_mem[0] = (DADDR_SIZE - 1) as f64;
        let mut instruction_count = 0;

        for (index, raw) in program.lines().enumerate() {
            let line_no = index + 1;
            let line = raw.trim();
            if line.is_empty() || line.starts_with('*') {
                continue;
            }
            let err = |msg: &str| format!("Linea {}: {} -> '{}'", line_no, msg, line);
            let (loc_text, rest) = line.split_once(':').ok_or_else(|| err("Missing colon"))?;
            let loc: usize = loc_text.trim().parse().map_err(|_| err("Bad location"))?;
            if loc >= IADDR_SIZE {
                return Err(err("Location too large"));
            }
            let rest = rest.trim_start();
            let op_end = rest
                .find(|c: char| !c.is_ascii_alphanumeric())
                .unwrap_or(rest.len());
            let op = OpCode::parse(&rest[..op_end]).ok_or_else(|| err("Illegal opcode"))?;
            // los operandos terminan en el primer espacio o tabulador después de ellos
            let args: String = rest[op_end..]
                .trim_start()
                .chars()
                .take_while(|c| !c.is_whitespace())
                .collect();
            let reg = |text: &str, what: &str| -> Result<i32, String> {
                let n: i32 = text.trim().parse().map_err(|_| err(what))?;
                if n < 0 || n as usize >= NO_REGS {
                    return Err(err(what));
                }
                Ok(n)
            };
            let instruction = match op.class() {
                OpClass::RR => {
                    let parts: Vec<&str> = args.split(',').collect();
                    if parts.len() != 3 {
                        return Err(err("Missing comma"));
                    }
                    Instruction {
                        op,
                        arg1: reg(parts[0], "Bad first register")?,
                        arg2: reg(parts[1], "Bad second register")? as f64,
                        arg3: reg(parts[2], "Bad third register")?,
                    }
                }
                OpClass::RM | OpClass::RA => {
                    let (r, rest) = args.split_once(',').ok_or_else(|| err("Missing comma"))?;
                    let (d, s) = rest.split_once('(').ok_or_else(|| err("Missing LParen"))?;
                    let s = s.strip_suffix(')').unwrap_or(s);
                    Instruction {
                        op,
                        arg1: reg(r, "Bad first register")?,
                        arg2: d.trim().parse().map_err(|_| err("Bad displacement"))?,
                        arg3: reg(s, "Bad second register")?,
                    }
                }
            };
            i_mem[loc] = instruction;
            instruction_count += 1;
        }

        Ok(Self {
            i_mem,
            d_mem,
            reg: [0.0; NO_REGS],
            instruction_count,
            steps: 0,
            input: VecDeque::new(),
            output: String::new(),
            last_effect: String::new(),
            var_names: HashMap::new(),
            temp_floor: None,
        })
    }

    pub fn provide_input(&mut self, value: f64) {
        self.input.push_back(value);
    }

    /// Devuelve y vacía la salida acumulada por OUT / OUTC.
    pub fn take_output(&mut self) -> String {
        std::mem::take(&mut self.output)
    }

    pub fn pc(&self) -> usize {
        self.reg[PC_REG] as usize
    }

    /// stepTM: ejecuta una instrucción.
    pub fn step(&mut self) -> StepResult {
        let pc = self.reg[PC_REG];
        if pc < 0.0 || pc as usize >= IADDR_SIZE {
            return StepResult::ImemErr;
        }
        let pc = pc as usize;
        let inst = self.i_mem[pc];
        if inst.op == OpCode::In && self.input.is_empty() {
            return StepResult::NeedInput;
        }
        self.reg[PC_REG] = (pc + 1) as f64;
        self.steps += 1;

        let r = inst.arg1 as usize;
        let s = inst.arg3 as usize;
        let t = inst.arg3 as usize;
        let s_rr = inst.arg2 as usize;
        // dirección efectiva para RM / RA
        let m = inst.arg2 + self.reg[s];

        let v = format_value;
        match inst.op {
            OpCode::Halt => {
                self.last_effect = "HALT: fin del programa".into();
                return StepResult::Halt;
            }
            OpCode::In => {
                self.reg[r] = self.input.pop_front().unwrap_or(0.0);
                self.last_effect = format!("reg[{}] = {} (dato leído)", r, v(self.reg[r]));
            }
            OpCode::Out => {
                self.output.push_str(&format_value(self.reg[r]));
                self.last_effect = format!("escribe {}", v(self.reg[r]));
            }
            OpCode::Outc => {
                let c = char::from_u32(self.reg[r] as u32).unwrap_or('?');
                self.output.push(c);
                self.last_effect = format!("escribe el carácter {:?}", c);
            }
            OpCode::Add | OpCode::Sub | OpCode::Mul | OpCode::Div | OpCode::Divi => {
                let (a, b) = (self.reg[s_rr], self.reg[t]);
                let (symbol, value) = match inst.op {
                    OpCode::Add => ("+", a + b),
                    OpCode::Sub => ("-", a - b),
                    OpCode::Mul => ("*", a * b),
                    _ => {
                        if b == 0.0 {
                            return StepResult::ZeroDivide;
                        }
                        if inst.op == OpCode::Divi {
                            ("div", (a / b).trunc())
                        } else {
                            ("/", a / b)
                        }
                    }
                };
                self.reg[r] = value;
                self.last_effect = format!("reg[{}] = {} {} {} = {}", r, v(a), symbol, v(b), v(value));
            }
            OpCode::Ld | OpCode::St => {
                let addr = m.round();
                if addr < 0.0 || addr as usize >= DADDR_SIZE {
                    return StepResult::DmemErr;
                }
                let addr = addr as usize;
                let place = self.mem_name(addr);
                if inst.op == OpCode::Ld {
                    self.reg[r] = self.d_mem[addr];
                    self.last_effect = format!("reg[{}] = {} = {}", r, place, v(self.reg[r]));
                } else {
                    self.d_mem[addr] = self.reg[r];
                    if addr != 0 && !self.var_names.contains_key(&addr) {
                        self.temp_floor = Some(self.temp_floor.map_or(addr, |f| f.min(addr)));
                    }
                    self.last_effect = format!("{} = reg[{}] = {}", place, r, v(self.reg[r]));
                }
            }
            OpCode::Lda => {
                self.reg[r] = m;
                self.last_effect = if r == PC_REG {
                    format!("salta a la instrucción {}", v(m))
                } else {
                    format!("reg[{}] = {} + reg[{}] = {}", r, v(inst.arg2), s, v(m))
                };
            }
            OpCode::Ldc => {
                self.reg[r] = inst.arg2;
                self.last_effect = format!("reg[{}] = {}", r, v(inst.arg2));
            }
            OpCode::Jlt | OpCode::Jle | OpCode::Jgt | OpCode::Jge | OpCode::Jeq | OpCode::Jne => {
                let value = self.reg[r];
                let (cond, taken) = match inst.op {
                    OpCode::Jlt => ("< 0", value < 0.0),
                    OpCode::Jle => ("<= 0", value <= 0.0),
                    OpCode::Jgt => ("> 0", value > 0.0),
                    OpCode::Jge => (">= 0", value >= 0.0),
                    OpCode::Jeq => ("== 0", value == 0.0),
                    _ => ("!= 0", value != 0.0),
                };
                if taken {
                    self.reg[PC_REG] = m;
                }
                self.last_effect = format!(
                    "reg[{}] = {} {}? {}",
                    r,
                    v(value),
                    cond,
                    if taken { format!("sí → salta a {}", v(m)) } else { "no → sigue".into() }
                );
            }
        }
        StepResult::Okay
    }

    fn mem_name(&self, addr: usize) -> String {
        match self.var_names.get(&addr) {
            Some(name) => format!("dMem[{}] ({})", addr, name),
            None if addr >= DADDR_SIZE - 64 => format!("dMem[{}] (temporal)", addr),
            None => format!("dMem[{}]", addr),
        }
    }

    /// Ejecuta hasta HALT, error, petición de entrada o `max_steps` pasos.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn run(&mut self, max_steps: u64) -> StepResult {
        for _ in 0..max_steps {
            let result = self.step();
            if result != StepResult::Okay {
                return result;
            }
        }
        StepResult::StepLimit
    }

    /// Texto de una instrucción como la muestra writeInstruction de tm.c.
    pub fn instruction_text(&self, loc: usize) -> String {
        let inst = &self.i_mem[loc];
        match inst.op.class() {
            OpClass::RR => format!(
                "{:5}: {:>6}{:3},{},{}",
                loc,
                inst.op.name(),
                inst.arg1,
                inst.arg2 as i32,
                inst.arg3
            ),
            _ => format!(
                "{:5}: {:>6}{:3},{}({})",
                loc,
                inst.op.name(),
                inst.arg1,
                super::code::format_constant(inst.arg2),
                inst.arg3
            ),
        }
    }
}

/// Formato de los valores que imprime OUT.
pub fn format_value(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        let text = format!("{:.4}", value);
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}
