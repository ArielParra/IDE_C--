//! Código intermedio de tres direcciones (equivalente a intermedio.c).
//!
//! Salida didáctica paralela al generador TM: recorre el mismo árbol validado
//! y escribe operaciones con temporales simbólicos (t1, t2, ...) y etiquetas
//! (L1, L2, ...). No es la entrada de la máquina TM.

use super::cgen::unquote;
use crate::models::ast::AstNode;

struct Intermedio {
    out: Vec<String>,
    temp_count: usize,
    label_count: usize,
}

/// generarCodigoIntermedio: devuelve el texto del archivo .ci.
pub fn generar_codigo_intermedio(raiz: &AstNode) -> String {
    let mut generador = Intermedio {
        out: Vec::new(),
        temp_count: 0,
        label_count: 0,
    };
    generador.stmt(raiz);
    generador.out.push("halt".to_string());

    let mut text = String::from(
        "# CODIGO INTERMEDIO DE TRES DIRECCIONES - C--\n\
         # Salida didactica generada desde el arbol validado; NO es la entrada de la TM.\n\
         # Los temporales t1, t2... y etiquetas L1, L2... son simbolicos.\n\n",
    );
    for line in generador.out {
        text.push_str(&line);
        text.push('\n');
    }
    text
}

impl Intermedio {
    fn new_temp(&mut self) -> String {
        self.temp_count += 1;
        format!("t{}", self.temp_count)
    }

    fn new_label(&mut self) -> String {
        self.label_count += 1;
        format!("L{}", self.label_count)
    }

    fn emit(&mut self, line: String) {
        self.out.push(line);
    }

    fn stmt(&mut self, node: &AstNode) {
        match node.label.as_str() {
            "Program" | "MainProgram" | "DeclarationList" | "ThenBlock" | "ElseBlock"
            | "WhileBody" | "DoBody" => {
                for child in &node.children {
                    if child.label != "main" {
                        self.stmt(child);
                    }
                }
            }
            "VariableDeclaration" => {
                let ty = node
                    .children
                    .iter()
                    .find_map(|c| c.label.strip_prefix("type: "))
                    .unwrap_or("int")
                    .to_string();
                if let Some(ids) = node.children.iter().find(|c| c.label == "Identifiers") {
                    for id in &ids.children {
                        self.emit(format!("declare {} {}", ty, id.label));
                    }
                }
            }
            "Assignment" => {
                let name = id_name(&node.children[0]);
                if let Some(expr) = node.children.get(1).and_then(expression_of) {
                    let value = self.expr(expr);
                    self.emit(format!("{} = {}", name, value));
                }
            }
            "ExpressionStatement" => {
                if let Some(expr) = expression_of(node) {
                    self.expr(expr);
                }
            }
            "Selection" => {
                let cond = self.expr(&node.children[1]);
                let else_label = self.new_label();
                self.emit(format!("if_false {} goto {}", cond, else_label));
                if let Some(then_part) = node.children.iter().find(|c| c.label == "ThenBlock") {
                    self.stmt(then_part);
                }
                if let Some(else_part) = node.children.iter().find(|c| c.label == "ElseBlock") {
                    let end_label = self.new_label();
                    self.emit(format!("goto {}", end_label));
                    self.emit(format!("label {}", else_label));
                    self.stmt(else_part);
                    self.emit(format!("label {}", end_label));
                } else {
                    self.emit(format!("label {}", else_label));
                }
            }
            "Iteration" => {
                let start = self.new_label();
                let end = self.new_label();
                self.emit(format!("label {}", start));
                let cond = self.expr(&node.children[1]);
                self.emit(format!("if_false {} goto {}", cond, end));
                if let Some(body) = node.children.iter().find(|c| c.label == "WhileBody") {
                    self.stmt(body);
                }
                self.emit(format!("goto {}", start));
                self.emit(format!("label {}", end));
            }
            "Repetition" => {
                let start = self.new_label();
                self.emit(format!("label {}", start));
                if let Some(body) = node.children.iter().find(|c| c.label == "DoBody") {
                    self.stmt(body);
                }
                let is_until = node.children.iter().any(|c| c.label == "until");
                if let Some(test) = node.children.last() {
                    let cond = self.expr(test);
                    if is_until {
                        self.emit(format!("if_false {} goto {}", cond, start));
                    } else {
                        self.emit(format!("if_true {} goto {}", cond, start));
                    }
                }
            }
            "Input" => {
                if let Some(target) = node.children.first() {
                    self.emit(format!("read {}", id_name(target)));
                }
            }
            "Output" => {
                if let Some(chain) = node.children.iter().find(|c| c.label == "OutputChain") {
                    for operand in &chain.children {
                        if let Some(raw) = operand.label.strip_prefix("string: ") {
                            self.emit(format!("write \"{}\"", unquote(raw).escape_default()));
                        } else {
                            let value = self.expr(operand);
                            self.emit(format!("write {}", value));
                        }
                    }
                }
                self.emit("writeln".to_string());
            }
            _ => {
                self.expr(node);
            }
        }
    }

    /// Devuelve el operando (variable, constante o temporal) con el resultado.
    fn expr(&mut self, node: &AstNode) -> String {
        let label = node.label.as_str();
        if label == "ExpressionStatement" {
            return expression_of(node).map(|e| self.expr(e)).unwrap_or_default();
        }
        if let Some(value) = label.strip_prefix("number: ") {
            return value.trim().to_string();
        }
        if let Some(value) = label.strip_prefix("bool: ") {
            return value.trim().to_string();
        }
        if let Some(name) = label.strip_prefix("id: ") {
            return name.trim().to_string();
        }
        if let Some(raw) = label.strip_prefix("string: ") {
            return raw.trim().to_string();
        }
        if label.starts_with("Prefix(") || label.starts_with("Postfix(") || label.starts_with("UnaryOp(") {
            let name = node.children.first().map(id_name).unwrap_or_default();
            let op = if label.contains("++") { "+" } else { "-" };
            if label.starts_with("Prefix(") {
                self.emit(format!("{} = {} {} 1", name, name, op));
                return name;
            }
            let old = self.new_temp();
            self.emit(format!("{} = {}", old, name));
            self.emit(format!("{} = {} {} 1", name, name, op));
            return old;
        }
        if label == "Negate" {
            if let Some(raw) = node.children[0].label.strip_prefix("number: ") {
                return format!("-{}", raw.trim());
            }
        }
        if label == "Negate" || label == "Not" {
            let operand = self.expr(&node.children[0]);
            let t = self.new_temp();
            let op = if label == "Negate" { "-" } else { "!" };
            self.emit(format!("{} = {} {}", t, op, operand));
            return t;
        }
        let op = if label == "LogicalAnd" {
            Some("&&")
        } else if label == "LogicalOr" {
            Some("||")
        } else if label == "Power" {
            Some("^")
        } else {
            label
                .split_once('(')
                .and_then(|(_, rest)| rest.strip_suffix(')'))
        };
        if let (Some(op), 2) = (op, node.children.len()) {
            let left = self.expr(&node.children[0]);
            let right = self.expr(&node.children[1]);
            let t = self.new_temp();
            self.emit(format!("{} = {} {} {}", t, left, op, right));
            return t;
        }
        String::new()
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
