//! Utilidades de emisión de instrucciones TM (equivalente a code.h / code.c
//! del compilador TINY de Louden).
//!
//! A diferencia de code.c, las instrucciones no se escriben directamente en un
//! FILE*: se guardan en una lista para que los saltos reservados con
//! `emit_skip` se rellenen en su lugar y el listado .tm quede en orden de
//! dirección.

/// pc = contador de programa
pub const PC: i32 = 7;
/// mp = "memory pointer": apunta al tope de la memoria (temporales)
pub const MP: i32 = 6;
/// gp = "global pointer": base de las variables globales
pub const GP: i32 = 5;
use crate::models::ast::AstNode;

/// acumulador
pub const AC: i32 = 0;
/// segundo acumulador
pub const AC1: i32 = 1;

enum Line {
    Comment(String),
    Instr(String),
    /// Posición reservada por emit_skip y todavía no rellenada.
    Pending(i32),
}

pub struct Emitter {
    lines: Vec<Line>,
    /// Posición TM de la instrucción que se está escribiendo
    emit_loc: i32,
    /// Posición TM más alta escrita hasta ahora
    high_emit_loc: i32,
    trace_code: bool,
    /// Árbol del procedimiento de generación: cada nodo visitado guarda las
    /// instrucciones que produjo y las reservas/rellenos de saltos.
    gen_stack: Vec<AstNode>,
}

impl Emitter {
    pub fn new(trace_code: bool) -> Self {
        Self {
            lines: Vec::new(),
            emit_loc: 0,
            high_emit_loc: 0,
            trace_code,
            gen_stack: vec![AstNode::new("Generación de código TM (codeGen)")],
        }
    }

    /// Abre un nodo en el árbol de generación (posición en el fuente opcional).
    pub fn enter(&mut self, label: String, line: Option<usize>, column: Option<usize>) {
        self.gen_stack.push(AstNode::new(label).with_opt_pos(line, column));
    }

    /// Cierra el nodo actual del árbol de generación.
    pub fn leave(&mut self) {
        if self.gen_stack.len() > 1 {
            let node = self.gen_stack.pop().expect("gen node");
            self.gen_stack.last_mut().expect("gen root").add_child(node);
        }
    }

    /// Agrega una nota explicativa al nodo actual del árbol de generación.
    pub fn note(&mut self, text: String) {
        if let Some(node) = self.gen_stack.last_mut() {
            node.add_child(AstNode::new(format!("↳ {}", text)));
        }
    }

    /// emitComment: agrega una línea de comentario si TraceCode está activo.
    pub fn emit_comment(&mut self, c: &str) {
        if self.trace_code {
            self.lines.push(Line::Comment(format!("* {}", c)));
        }
    }

    /// emitRO: instrucción de solo registros (HALT, IN, OUT, ADD, SUB, ...).
    pub fn emit_ro(&mut self, op: &str, r: i32, s: i32, t: i32, c: &str) {
        let text = format!("{:3}:  {:>5}  {},{},{} ", self.emit_loc, op, r, s, t);
        self.put(text, c);
    }

    /// emitRM: instrucción registro-memoria (LD, ST, LDA, LDC, Jxx).
    pub fn emit_rm(&mut self, op: &str, r: i32, d: i32, s: i32, c: &str) {
        let text = format!("{:3}:  {:>5}  {},{}({}) ", self.emit_loc, op, r, d, s);
        self.put(text, c);
    }

    /// LDC con una constante numérica (entera o real).
    pub fn emit_ldc(&mut self, r: i32, value: f64, c: &str) {
        let text = format!(
            "{:3}:  {:>5}  {},{}({}) ",
            self.emit_loc,
            "LDC",
            r,
            format_constant(value),
            AC
        );
        self.put(text, c);
    }

    /// emitSkip: reserva `how_many` posiciones para rellenarlas después y
    /// devuelve la posición actual.
    pub fn emit_skip(&mut self, how_many: i32) -> i32 {
        let i = self.emit_loc;
        if how_many > 0 {
            self.note(format!(
                "emitSkip: reserva la posición {} para un salto cuyo destino aún no se conoce",
                i
            ));
        }
        for loc in self.emit_loc..self.emit_loc + how_many {
            self.lines.push(Line::Pending(loc));
        }
        self.emit_loc += how_many;
        if self.high_emit_loc < self.emit_loc {
            self.high_emit_loc = self.emit_loc;
        }
        i
    }

    /// emitBackup: regresa a una posición reservada previamente.
    pub fn emit_backup(&mut self, loc: i32) {
        if loc > self.high_emit_loc {
            self.emit_comment("BUG in emitBackup");
        }
        self.note(format!("emitBackup: regresa a la posición reservada {} para rellenarla", loc));
        self.emit_loc = loc;
    }

    /// emitRestore: vuelve a la posición más alta aún no escrita.
    pub fn emit_restore(&mut self) {
        self.note(format!("emitRestore: continúa escribiendo en la posición {}", self.high_emit_loc));
        self.emit_loc = self.high_emit_loc;
    }

    /// emitRM_Abs: convierte una dirección absoluta en un desplazamiento
    /// relativo al pc: a - (emitLoc + 1).
    pub fn emit_rm_abs(&mut self, op: &str, r: i32, a: i32, c: &str) {
        let d = a - (self.emit_loc + 1);
        self.note(format!(
            "emitRM_Abs: destino absoluto {} → desplazamiento {} - ({} + 1) = {} relativo a pc",
            a, a, self.emit_loc, d
        ));
        self.emit_rm(op, r, d, PC, c);
    }

    fn put(&mut self, mut text: String, c: &str) {
        let backpatch = self.emit_loc < self.high_emit_loc;
        let mut gen_label = format!("TM {}", text.trim());
        if !c.is_empty() {
            gen_label.push_str(&format!("   ; {}", c));
        }
        if backpatch {
            gen_label.push_str("   (relleno de salto)");
        }
        if let Some(node) = self.gen_stack.last_mut() {
            node.add_child(AstNode::new(gen_label));
        }
        if self.trace_code && !c.is_empty() {
            text.push('\t');
            text.push_str(c);
        }
        let loc = self.emit_loc;
        // Si la posición fue reservada por emit_skip, se rellena en su lugar.
        if let Some(slot) = self
            .lines
            .iter_mut()
            .find(|line| matches!(line, Line::Pending(pending) if *pending == loc))
        {
            *slot = Line::Instr(text);
        } else {
            self.lines.push(Line::Instr(text));
        }
        self.emit_loc += 1;
        if self.high_emit_loc < self.emit_loc {
            self.high_emit_loc = self.emit_loc;
        }
    }

    /// Texto final del archivo .tm y árbol del procedimiento de generación.
    pub fn finish(mut self) -> (String, AstNode) {
        while self.gen_stack.len() > 1 {
            self.leave();
        }
        let gen_tree = self.gen_stack.pop().expect("gen root");
        let mut out = String::new();
        for line in self.lines {
            match line {
                Line::Comment(text) => out.push_str(&text),
                Line::Instr(text) => out.push_str(text.trim_end_matches(' ')),
                Line::Pending(loc) => out.push_str(&format!("{:3}:  {:>5}  0,0,0 ", loc, "HALT")),
            }
            out.push('\n');
        }
        (out, gen_tree)
    }
}

/// Formato de constantes en el listado .tm: entero si no tiene parte
/// fraccionaria, real en caso contrario.
pub fn format_constant(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        let text = format!("{:.6}", value);
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}
