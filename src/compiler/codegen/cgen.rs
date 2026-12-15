//! Generador de código TM (equivalente a cgen.c del compilador TINY).
//!
//! Recorre el árbol sintáctico ya validado por el análisis semántico y emite
//! instrucciones para la máquina TM usando las rutinas de `code.rs`.
//!
//! Correspondencia entre los nodos de C-- y los de TINY:
//!
//! | Nodo C--               | Nodo TINY | Traducción                                   |
//! |------------------------|-----------|----------------------------------------------|
//! | Assignment             | AssignK   | expresión en ac; ST ac,dir(gp)               |
//! | Input (cin >>)         | ReadK     | IN ac; ST ac,dir(gp)                         |
//! | Output (cout <<)       | WriteK    | OUT ac por número, OUTC por carácter         |
//! | Selection (if)         | IfK       | JEQ al else / LDA pc al final                |
//! | Repetition (do..until) | RepeatK   | JEQ de regreso al cuerpo                     |
//! | Repetition (do..while) | —         | JNE de regreso al cuerpo                     |
//! | Iteration (while)      | —         | prueba al inicio, JEQ a la salida, LDA atrás |
//! | number / bool          | ConstK    | LDC ac,valor(0)                              |
//! | id                     | IdK       | LD ac,dir(gp)                                |
//! | AddOp/MulOp/Relational | OpK       | push izq en mp, der en ac, operación         |
//!
//! Extensiones respecto a la TM original (ver tm.rs): los registros y la
//! memoria guardan números reales, DIVI realiza división entera y OUTC
//! imprime un carácter (para las cadenas de `cout`).

use std::collections::HashMap;

use super::code::{Emitter, AC, AC1, GP, MP, PC};
use crate::compiler::semantic::{SemanticType, Symbol};
use crate::models::ast::AstNode;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ty {
    Int,
    Float,
    Bool,
    Str,
}

impl Ty {
    fn from_semantic(t: &SemanticType) -> Ty {
        match t {
            SemanticType::Float => Ty::Float,
            SemanticType::Bool => Ty::Bool,
            SemanticType::String => Ty::Str,
            _ => Ty::Int,
        }
    }
}

struct VarInfo {
    addr: i32,
    ty: Ty,
}

pub struct CodeGenerator<'a> {
    em: Emitter,
    /// Desplazamiento de los temporales respecto a mp; decrece al guardar
    /// y crece al recuperar (igual que tmpOffset en cgen.c).
    tmp_offset: i32,
    scopes: Vec<HashMap<String, VarInfo>>,
    symbols: &'a [Symbol],
    next_addr: i32,
}

/// codeGen: genera el texto del archivo .tm para el árbol validado y el árbol
/// del procedimiento (qué instrucciones produjo cada nodo).
pub fn code_gen(syntax_tree: &AstNode, symbols: &[Symbol], codefile: &str) -> (String, AstNode) {
    let mut generator = CodeGenerator {
        em: Emitter::new(true),
        tmp_offset: 0,
        scopes: vec![HashMap::new()],
        symbols,
        next_addr: 1,
    };
    let em = &mut generator.em;
    em.emit_comment("C-- Compilation to TM Code");
    em.emit_comment(&format!("File: {}", codefile));
    em.enter(
        "Preludio estándar — mp toma la dirección máxima de memoria (dMem[0]) y se limpia dMem[0]".into(),
        None,
        None,
    );
    em.emit_comment("Standard prelude:");
    em.emit_rm("LD", MP, 0, AC, "load maxaddress from location 0");
    em.emit_rm("ST", AC, 0, AC, "clear location 0");
    em.emit_comment("End of standard prelude.");
    em.leave();
    generator.c_gen(syntax_tree);
    generator.em.enter("Fin de ejecución — HALT detiene la máquina".into(), None, None);
    generator.em.emit_comment("End of execution.");
    generator.em.emit_ro("HALT", 0, 0, 0, "");
    generator.em.leave();
    generator.em.finish()
}

impl CodeGenerator<'_> {
    /// cGen: recorre los nodos. En C-- los hermanos son los hijos de las
    /// listas (DeclarationList, ThenBlock, ...), por eso se itera sobre ellos.
    fn c_gen(&mut self, tree: &AstNode) {
        match tree.label.as_str() {
            "Program" | "MainProgram" | "DeclarationList" => {
                for child in &tree.children {
                    if child.label != "main" {
                        self.c_gen(child);
                    }
                }
            }
            "ThenBlock" | "ElseBlock" | "WhileBody" | "DoBody" => self.gen_block(tree),
            _ => self.gen_stmt(tree),
        }
    }

    fn gen_block(&mut self, block: &AstNode) {
        let role = match block.label.as_str() {
            "ThenBlock" => "parte verdadera del if (nuevo ámbito)",
            "ElseBlock" => "parte falsa del if (nuevo ámbito)",
            "WhileBody" => "cuerpo del while (nuevo ámbito)",
            _ => "cuerpo del do (nuevo ámbito)",
        };
        self.em.enter(format!("{} — {}", block.label, role), block.line, block.column);
        self.scopes.push(HashMap::new());
        for child in &block.children {
            self.c_gen(child);
        }
        self.scopes.pop();
        self.em.leave();
    }

    /// genStmt: sentencias. Cada sentencia abre un nodo en el árbol de generación.
    fn gen_stmt(&mut self, tree: &AstNode) {
        if is_expression(&tree.label) {
            self.gen_exp(tree);
            return;
        }
        let label = self.describe_stmt(tree);
        self.em.enter(label, tree.line, tree.column);
        self.gen_stmt_inner(tree);
        self.em.leave();
    }

    fn describe_stmt(&self, tree: &AstNode) -> String {
        let first_name = tree.children.first().map(id_name).unwrap_or_default();
        match tree.label.as_str() {
            "VariableDeclaration" => "VariableDeclaration — asigna direcciones de dMem según la tabla de símbolos (no emite instrucciones)".into(),
            "Assignment" => format!(
                "Assignment {} — AssignK: evalúa la expresión en ac y la guarda con ST en dMem[{}]",
                first_name,
                self.st_lookup(&first_name).0
            ),
            "ExpressionStatement" => "ExpressionStatement — evalúa la expresión por su efecto (++ / --)".into(),
            "Selection" => "Selection (if) — IfK: evalúa la condición en ac; JEQ salta al else/fin cuando es 0 (falsa)".into(),
            "Iteration" => "Iteration (while) — evalúa la condición al inicio; JEQ sale si es falsa; LDA regresa a la prueba".into(),
            "Repetition" => {
                if tree.children.iter().any(|c| c.label == "until") {
                    "Repetition (do..until) — RepeatK: cuerpo y condición; JEQ regresa al cuerpo mientras sea falsa".into()
                } else {
                    "Repetition (do..while) — cuerpo y condición; JNE regresa al cuerpo mientras sea verdadera".into()
                }
            }
            "Input" => format!(
                "Input (cin >> {}) — ReadK: IN lee el dato en ac y ST lo guarda en dMem[{}]",
                first_name,
                self.st_lookup(&first_name).0
            ),
            "Output" => "Output (cout) — WriteK: OUT escribe cada expresión; LDC + OUTC escribe cada carácter de las cadenas".into(),
            other => other.to_string(),
        }
    }

    fn gen_stmt_inner(&mut self, tree: &AstNode) {
        match tree.label.as_str() {
            "VariableDeclaration" => self.gen_declaration(tree),

            "Assignment" => {
                let name = id_name(&tree.children[0]);
                self.em.emit_comment(&format!("-> assign {}", name));
                if let Some(expr) = tree.children.get(1).and_then(expression_of) {
                    self.gen_exp(expr);
                    let (loc, _) = self.st_lookup(&name);
                    self.em.emit_rm("ST", AC, loc, GP, &format!("assign: store {}", name));
                }
                self.em.emit_comment("<- assign");
            }

            "ExpressionStatement" => {
                if let Some(expr) = expression_of(tree) {
                    self.em.emit_comment("-> expression statement");
                    self.gen_exp(expr);
                    self.em.emit_comment("<- expression statement");
                }
            }

            "Selection" => {
                self.em.emit_comment("-> if");
                let test = &tree.children[1];
                let then_part = tree.children.iter().find(|c| c.label == "ThenBlock");
                let else_part = tree.children.iter().find(|c| c.label == "ElseBlock");
                self.gen_exp(test);
                let saved_loc1 = self.em.emit_skip(1);
                self.em.emit_comment("if: jump to else belongs here");
                if let Some(p2) = then_part {
                    self.c_gen(p2);
                }
                if let Some(p3) = else_part {
                    let saved_loc2 = self.em.emit_skip(1);
                    self.em.emit_comment("if: jump to end belongs here");
                    let current_loc = self.em.emit_skip(0);
                    self.em.emit_backup(saved_loc1);
                    self.em.emit_rm_abs("JEQ", AC, current_loc, "if: jmp to else");
                    self.em.emit_restore();
                    self.c_gen(p3);
                    let current_loc = self.em.emit_skip(0);
                    self.em.emit_backup(saved_loc2);
                    self.em.emit_rm_abs("LDA", PC, current_loc, "jmp to end");
                    self.em.emit_restore();
                } else {
                    let current_loc = self.em.emit_skip(0);
                    self.em.emit_backup(saved_loc1);
                    self.em.emit_rm_abs("JEQ", AC, current_loc, "if: jmp to end");
                    self.em.emit_restore();
                }
                self.em.emit_comment("<- if");
            }

            "Iteration" => {
                self.em.emit_comment("-> while");
                let test = &tree.children[1];
                let body = tree.children.iter().find(|c| c.label == "WhileBody");
                let saved_loc1 = self.em.emit_skip(0);
                self.em.emit_comment("while: test comes back here");
                self.gen_exp(test);
                let saved_loc2 = self.em.emit_skip(1);
                self.em.emit_comment("while: jump to end belongs here");
                if let Some(body) = body {
                    self.c_gen(body);
                }
                self.em.emit_rm_abs("LDA", PC, saved_loc1, "while: jmp back to test");
                let current_loc = self.em.emit_skip(0);
                self.em.emit_backup(saved_loc2);
                self.em.emit_rm_abs("JEQ", AC, current_loc, "while: jmp to end");
                self.em.emit_restore();
                self.em.emit_comment("<- while");
            }

            "Repetition" => {
                let body = tree.children.iter().find(|c| c.label == "DoBody");
                let is_until = tree.children.iter().any(|c| c.label == "until");
                let test = tree.children.last();
                self.em.emit_comment(if is_until { "-> do-until" } else { "-> do-while" });
                let saved_loc1 = self.em.emit_skip(0);
                self.em.emit_comment("repeat: jump after body comes back here");
                if let Some(body) = body {
                    self.c_gen(body);
                }
                if let Some(test) = test {
                    self.gen_exp(test);
                }
                if is_until {
                    // until: se repite mientras la condición sea falsa
                    self.em.emit_rm_abs("JEQ", AC, saved_loc1, "until: jmp back to body");
                } else {
                    // while: se repite mientras la condición sea verdadera
                    self.em.emit_rm_abs("JNE", AC, saved_loc1, "do-while: jmp back to body");
                }
                self.em.emit_comment("<- repeat");
            }

            "Input" => {
                if let Some(target) = tree.children.first() {
                    let name = id_name(target);
                    let (loc, _) = self.st_lookup(&name);
                    self.em.emit_ro("IN", AC, 0, 0, &format!("read value for {}", name));
                    self.em.emit_rm("ST", AC, loc, GP, &format!("read: store {}", name));
                }
            }

            "Output" => {
                self.em.emit_comment("-> cout");
                if let Some(chain) = tree.children.iter().find(|c| c.label == "OutputChain") {
                    for operand in &chain.children {
                        if let Some(raw) = operand.label.strip_prefix("string: ") {
                            for ch in unquote(raw).chars() {
                                self.em.emit_ldc(AC, ch as u32 as f64, &format!("char '{}'", ch.escape_default()));
                                self.em.emit_ro("OUTC", AC, 0, 0, "write char");
                            }
                        } else {
                            self.gen_exp(operand);
                            self.em.emit_ro("OUT", AC, 0, 0, "write ac");
                        }
                    }
                }
                self.em.emit_ldc(AC, 10.0, "newline");
                self.em.emit_ro("OUTC", AC, 0, 0, "end of cout line");
                self.em.emit_comment("<- cout");
            }

            _ => {
                if is_expression(&tree.label) {
                    self.gen_exp(tree);
                } else {
                    for child in &tree.children {
                        self.c_gen(child);
                    }
                }
            }
        }
    }

    fn gen_declaration(&mut self, tree: &AstNode) {
        let ty = tree
            .children
            .iter()
            .find_map(|c| c.label.strip_prefix("type: "))
            .map(|t| match t.trim() {
                "float" | "real" => Ty::Float,
                "bool" => Ty::Bool,
                _ => Ty::Int,
            })
            .unwrap_or(Ty::Int);
        let Some(ids) = tree.children.iter().find(|c| c.label == "Identifiers") else {
            return;
        };
        for id in &ids.children {
            let name = id.label.clone();
            // st_lookup: la dirección es la posición asignada en la tabla de símbolos
            let addr = self
                .symbols
                .iter()
                .find(|s| Some(s.line) == id.line && Some(s.column) == id.column && s.name == name)
                .map(|s| super::tm_address(s) as i32)
                .unwrap_or(self.next_addr);
            self.next_addr = self.next_addr.max(addr + 1);
            self.em.emit_comment(&format!("declare {} -> dMem[{}]", name, addr));
            self.scopes
                .last_mut()
                .expect("scope")
                .insert(name, VarInfo { addr, ty });
        }
    }

    /// st_lookup: dirección y tipo de una variable visible.
    fn st_lookup(&self, name: &str) -> (i32, Ty) {
        for scope in self.scopes.iter().rev() {
            if let Some(info) = scope.get(name) {
                return (info.addr, info.ty);
            }
        }
        // El análisis semántico garantiza que no ocurre; se usa la tabla global.
        self.symbols
            .iter()
            .find(|s| s.name == name)
            .map(|s| (super::tm_address(s) as i32, Ty::from_semantic(&s.data_type)))
            .unwrap_or((0, Ty::Int))
    }

    fn push_tmp(&mut self, comment: &str) -> i32 {
        let off = self.tmp_offset;
        self.em.emit_rm("ST", AC, off, MP, comment);
        self.tmp_offset -= 1;
        off
    }

    /// Tipo de una expresión (necesario para distinguir división entera).
    fn type_of(&self, node: &AstNode) -> Ty {
        let label = node.label.as_str();
        if let Some(raw) = label.strip_prefix("number: ") {
            return if raw.contains('.') { Ty::Float } else { Ty::Int };
        }
        if label.starts_with("bool: ")
            || label.starts_with("Relational(")
            || label == "LogicalAnd"
            || label == "LogicalOr"
            || label == "Not"
        {
            return Ty::Bool;
        }
        if label.starts_with("string: ") {
            return Ty::Str;
        }
        if let Some(name) = label.strip_prefix("id: ") {
            return self.st_lookup(name).1;
        }
        if label.starts_with("AddOp(") || label.starts_with("MulOp(") || label == "Power" {
            let left = node.children.first().map(|c| self.type_of(c)).unwrap_or(Ty::Int);
            let right = node.children.get(1).map(|c| self.type_of(c)).unwrap_or(Ty::Int);
            return if left == Ty::Float || right == Ty::Float { Ty::Float } else { Ty::Int };
        }
        node.children.first().map(|c| self.type_of(c)).unwrap_or(Ty::Int)
    }

    /// genExp: expresiones. El resultado queda en ac. Cada nodo abre un nodo
    /// en el árbol de generación con la regla de traducción aplicada.
    fn gen_exp(&mut self, tree: &AstNode) {
        if tree.label == "ExpressionStatement" {
            if let Some(expr) = expression_of(tree) {
                self.gen_exp(expr);
            }
            return;
        }
        let label = self.describe_exp(tree);
        self.em.enter(label, tree.line, tree.column);
        self.gen_exp_inner(tree);
        self.em.leave();
    }

    fn describe_exp(&self, tree: &AstNode) -> String {
        let label = tree.label.as_str();
        let both_int = || {
            tree.children.len() == 2
                && self.type_of(&tree.children[0]) == Ty::Int
                && self.type_of(&tree.children[1]) == Ty::Int
        };
        let rule = if label.starts_with("number: ") {
            "ConstK: LDC carga la constante en ac".to_string()
        } else if label.starts_with("bool: ") {
            "ConstK: LDC carga 1 (true) o 0 (false) en ac".to_string()
        } else if let Some(name) = label.strip_prefix("id: ") {
            format!("IdK: LD carga dMem[{}] (gp + {}) en ac", self.st_lookup(name).0, self.st_lookup(name).0)
        } else if label == "MulOp(/)" {
            if both_int() {
                "OpK: izquierda a temporal (mp), derecha en ac, izquierda en ac1; DIVI división entera (int / int)".to_string()
            } else {
                "OpK: izquierda a temporal (mp), derecha en ac, izquierda en ac1; DIV división real".to_string()
            }
        } else if label == "MulOp(%)" {
            "OpK: residuo calculado como a - (a DIVI b) * b con temporales en mp".to_string()
        } else if label.starts_with("AddOp(") || label.starts_with("MulOp(") {
            "OpK: izquierda a temporal (mp), derecha en ac, izquierda en ac1 y operación ac = ac1 op ac".to_string()
        } else if let Some(op) = label.strip_prefix("Relational(").and_then(|r| r.strip_suffix(')')) {
            let jump = match op {
                "<" => "JLT",
                "<=" => "JLE",
                ">" => "JGT",
                ">=" => "JGE",
                "==" => "JEQ",
                _ => "JNE",
            };
            format!("OpK: SUB calcula ac1 - ac y {} deja 1 (verdadero) o 0 (falso) en ac", jump)
        } else if label == "LogicalAnd" {
            "&& en cortocircuito: si un operando es 0 (JEQ) el resultado es 0 sin evaluar lo demás".to_string()
        } else if label == "LogicalOr" {
            "|| en cortocircuito: si un operando es distinto de 0 (JNE) el resultado es 1".to_string()
        } else if label == "Not" {
            "!: JEQ convierte 0 en 1 y cualquier otro valor en 0".to_string()
        } else if label == "Negate" {
            "menos unario: ac = 0 - ac".to_string()
        } else if label == "Power" {
            "potencia: resultado = 1; mientras exponente > 0: resultado *= base, exponente -= 1".to_string()
        } else if label.starts_with("Prefix(") {
            "prefijo: LD, LDA ±1, ST; el valor nuevo queda en ac".to_string()
        } else if label.starts_with("Postfix(") || label.starts_with("UnaryOp(") {
            "postfijo: LD, LDA ±1, ST; se deja el valor anterior en ac".to_string()
        } else {
            String::new()
        };
        if rule.is_empty() {
            label.to_string()
        } else {
            format!("{} — {}", label, rule)
        }
    }

    fn gen_exp_inner(&mut self, tree: &AstNode) {
        let label = tree.label.as_str();

        if let Some(raw) = label.strip_prefix("number: ") {
            let value: f64 = raw.trim().parse().unwrap_or(0.0);
            self.em.emit_ldc(AC, value, "load const");
            return;
        }

        if let Some(raw) = label.strip_prefix("bool: ") {
            let value = if raw.trim() == "true" { 1.0 } else { 0.0 };
            self.em.emit_ldc(AC, value, &format!("load bool {}", raw.trim()));
            return;
        }

        if let Some(name) = label.strip_prefix("id: ") {
            let (loc, _) = self.st_lookup(name);
            self.em.emit_rm("LD", AC, loc, GP, &format!("load id value {}", name));
            return;
        }

        if label.starts_with("Prefix(") || label.starts_with("Postfix(") || label.starts_with("UnaryOp(") {
            let delta = if label.contains("++") { 1 } else { -1 };
            let name = tree.children.first().map(id_name).unwrap_or_default();
            let (loc, _) = self.st_lookup(&name);
            let is_prefix = label.starts_with("Prefix(");
            self.em.emit_comment(&format!("-> {} {}", label, name));
            self.em.emit_rm("LD", AC, loc, GP, &format!("load id value {}", name));
            self.em.emit_rm("LDA", AC, delta, AC, if delta > 0 { "increment" } else { "decrement" });
            self.em.emit_rm("ST", AC, loc, GP, &format!("store {}", name));
            if !is_prefix {
                self.em.emit_rm("LDA", AC, -delta, AC, "postfix: keep old value in ac");
            }
            self.em.emit_comment(&format!("<- {}", label));
            return;
        }

        if label == "Negate" {
            if let Some(raw) = tree.children[0].label.strip_prefix("number: ") {
                let value: f64 = raw.trim().parse().unwrap_or(0.0);
                self.em.emit_ldc(AC, -value, "load const");
                return;
            }
            self.em.emit_comment("-> unary minus");
            self.gen_exp(&tree.children[0]);
            self.em.emit_ldc(AC1, 0.0, "load 0 in ac1");
            self.em.emit_ro("SUB", AC, AC1, AC, "op: 0 - ac");
            self.em.emit_comment("<- unary minus");
            return;
        }

        if label == "Not" {
            self.em.emit_comment("-> not");
            self.gen_exp(&tree.children[0]);
            self.emit_bool_from_jump("JEQ", "op !");
            self.em.emit_comment("<- not");
            return;
        }

        if label == "LogicalAnd" || label == "LogicalOr" {
            self.gen_logical(tree, label == "LogicalAnd");
            return;
        }

        if label == "Power" {
            self.gen_power(tree);
            return;
        }

        if label.starts_with("AddOp(") || label.starts_with("MulOp(") || label.starts_with("Relational(") {
            self.gen_binary(tree);
            return;
        }

        for child in &tree.children {
            self.gen_exp(child);
        }
    }

    /// OpK: izquierda a temporal, derecha en ac, izquierda en ac1, operación.
    fn gen_binary(&mut self, tree: &AstNode) {
        let label = tree.label.as_str();
        let op = label
            .split_once('(')
            .and_then(|(_, rest)| rest.strip_suffix(')'))
            .unwrap_or("");
        self.em.emit_comment(&format!("-> Op {}", op));
        let p1 = &tree.children[0];
        let p2 = &tree.children[1];
        self.gen_exp(p1);
        self.push_tmp("op: push left");
        self.gen_exp(p2);
        self.tmp_offset += 1;
        self.em.emit_rm("LD", AC1, self.tmp_offset, MP, "op: load left");

        let both_int = self.type_of(p1) == Ty::Int && self.type_of(p2) == Ty::Int;
        match op {
            "+" => self.em.emit_ro("ADD", AC, AC1, AC, "op +"),
            "-" => self.em.emit_ro("SUB", AC, AC1, AC, "op -"),
            "*" => self.em.emit_ro("MUL", AC, AC1, AC, "op *"),
            "/" => {
                if both_int {
                    self.em.emit_ro("DIVI", AC, AC1, AC, "op / (entera)");
                } else {
                    self.em.emit_ro("DIV", AC, AC1, AC, "op /");
                }
            }
            "%" => {
                // a % b = a - (a DIVI b) * b
                let left = self.tmp_offset;
                self.em.emit_rm("ST", AC1, left, MP, "op %: save left");
                self.tmp_offset -= 1;
                let right = self.push_tmp("op %: save right");
                self.em.emit_ro("DIVI", AC, AC1, AC, "op %: a / b (entera)");
                self.em.emit_rm("LD", AC1, right, MP, "op %: load right");
                self.em.emit_ro("MUL", AC, AC, AC1, "op %: (a / b) * b");
                self.em.emit_rm("LD", AC1, left, MP, "op %: load left");
                self.em.emit_ro("SUB", AC, AC1, AC, "op %: a - (a / b) * b");
                self.tmp_offset += 2;
            }
            "<" | "<=" | ">" | ">=" | "==" | "!=" => {
                self.em.emit_ro("SUB", AC, AC1, AC, &format!("op {}", op));
                let jump = match op {
                    "<" => "JLT",
                    "<=" => "JLE",
                    ">" => "JGT",
                    ">=" => "JGE",
                    "==" => "JEQ",
                    _ => "JNE",
                };
                self.emit_bool_from_jump(jump, "br if true");
            }
            _ => self.em.emit_comment("BUG: Unknown operator"),
        }
        self.em.emit_comment("<- Op");
    }

    /// Deja 1 en ac si el salto se cumple sobre ac y 0 en caso contrario.
    fn emit_bool_from_jump(&mut self, jump: &str, comment: &str) {
        self.em.emit_rm(jump, AC, 2, PC, comment);
        self.em.emit_ldc(AC, 0.0, "false case");
        self.em.emit_rm("LDA", PC, 1, PC, "unconditional jmp");
        self.em.emit_ldc(AC, 1.0, "true case");
    }

    /// && y || con evaluación en cortocircuito.
    fn gen_logical(&mut self, tree: &AstNode, is_and: bool) {
        let name = if is_and { "&&" } else { "||" };
        // && salta al caso falso si un operando es 0; || salta al verdadero si es distinto de 0
        let jump = if is_and { "JEQ" } else { "JNE" };
        self.em.emit_comment(&format!("-> Op {}", name));
        self.gen_exp(&tree.children[0]);
        let saved_left = self.em.emit_skip(1);
        self.gen_exp(&tree.children[1]);
        let saved_right = self.em.emit_skip(1);
        self.em.emit_ldc(AC, if is_and { 1.0 } else { 0.0 }, "no short-circuit result");
        let saved_end = self.em.emit_skip(1);
        let short_loc = self.em.emit_skip(0);
        self.em.emit_ldc(AC, if is_and { 0.0 } else { 1.0 }, "short-circuit result");
        let end_loc = self.em.emit_skip(0);

        self.em.emit_backup(saved_left);
        self.em.emit_rm_abs(jump, AC, short_loc, &format!("{}: short-circuit left", name));
        self.em.emit_backup(saved_right);
        self.em.emit_rm_abs(jump, AC, short_loc, &format!("{}: short-circuit right", name));
        self.em.emit_backup(saved_end);
        self.em.emit_rm_abs("LDA", PC, end_loc, "jmp to end");
        self.em.emit_restore();
        self.em.emit_comment("<- Op");
    }

    /// base ^ exponente con un ciclo de multiplicaciones (exponente entero >= 0).
    fn gen_power(&mut self, tree: &AstNode) {
        self.em.emit_comment("-> Op ^");
        self.gen_exp(&tree.children[0]);
        let base = self.push_tmp("pow: push base");
        self.gen_exp(&tree.children[1]);
        let exp = self.push_tmp("pow: push exponent");
        self.em.emit_ldc(AC, 1.0, "pow: result = 1");
        let result = self.push_tmp("pow: push result");

        let loop_loc = self.em.emit_skip(0);
        self.em.emit_comment("pow: loop test comes back here");
        self.em.emit_rm("LD", AC1, exp, MP, "pow: load exponent");
        let saved_exit = self.em.emit_skip(1);
        self.em.emit_rm("LD", AC, result, MP, "pow: load result");
        self.em.emit_rm("LD", AC1, base, MP, "pow: load base");
        self.em.emit_ro("MUL", AC, AC, AC1, "pow: result * base");
        self.em.emit_rm("ST", AC, result, MP, "pow: store result");
        self.em.emit_rm("LD", AC1, exp, MP, "pow: load exponent");
        self.em.emit_rm("LDA", AC1, -1, AC1, "pow: exponent - 1");
        self.em.emit_rm("ST", AC1, exp, MP, "pow: store exponent");
        self.em.emit_rm_abs("LDA", PC, loop_loc, "pow: jmp back to test");
        let exit_loc = self.em.emit_skip(0);
        self.em.emit_backup(saved_exit);
        self.em.emit_rm_abs("JLE", AC1, exit_loc, "pow: exit when exponent <= 0");
        self.em.emit_restore();
        self.em.emit_rm("LD", AC, result, MP, "pow: load result");
        self.tmp_offset += 3;
        self.em.emit_comment("<- Op");
    }
}

fn expression_of(node: &AstNode) -> Option<&AstNode> {
    if node.label == "ExpressionStatement" {
        node.children.iter().find(|c| c.label != "empty")
    } else {
        Some(node)
    }
}

fn id_name(node: &AstNode) -> String {
    node.label
        .strip_prefix("id: ")
        .unwrap_or(&node.label)
        .trim()
        .to_string()
}

fn is_expression(label: &str) -> bool {
    label.starts_with("id: ")
        || label.starts_with("number: ")
        || label.starts_with("bool: ")
        || label.starts_with("AddOp(")
        || label.starts_with("MulOp(")
        || label.starts_with("Relational(")
        || label.starts_with("Prefix(")
        || label.starts_with("Postfix(")
        || label.starts_with("UnaryOp(")
        || matches!(label, "Power" | "Not" | "Negate" | "LogicalAnd" | "LogicalOr")
}

pub(super) fn unquote(raw: &str) -> String {
    let raw = raw.trim();
    let inner = raw
        .strip_prefix('"')
        .and_then(|r| r.strip_suffix('"'))
        .unwrap_or(raw);
    inner
        .replace("\\n", "\n")
        .replace("\\t", "\t")
        .replace("\\\"", "\"")
}
