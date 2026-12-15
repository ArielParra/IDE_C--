//! Generación de código: del árbol semántico validado a la máquina TM.
//!
//! - `code`: rutinas de emisión (code.h / code.c)
//! - `cgen`: recorrido del árbol y traducción a TM (cgen.h / cgen.c)
//! - `intermedio`: código de tres direcciones didáctico (intermedio.c)
//! - `tm`: simulador de la máquina TM (tm.c)

pub mod cgen;
pub mod code;
pub mod intermedio;
pub mod tm;

use crate::compiler::lexer::analyze;
use crate::compiler::parser::build_ast_from_tokens;
use crate::compiler::semantic::{SemanticAnalyzer, Symbol};
use crate::models::ast::AstNode;

pub struct CompileOutput {
    /// Contenido del archivo .tm (entrada del simulador)
    pub tm_code: String,
    /// Contenido del archivo .ci (código de tres direcciones)
    pub ci_code: String,
    pub symbols: Vec<Symbol>,
    /// Árbol del procedimiento de generación (nodo → instrucciones TM)
    pub gen_tree: AstNode,
}

/// Dirección de la variable en la memoria de datos de la TM. El offset de la
/// tabla de símbolos empieza en 0 y dMem[0] lo reserva la TM (dirección máxima
/// al arrancar), así que las variables ocupan dMem[offset + 1].
pub fn tm_address(symbol: &Symbol) -> usize {
    symbol.offset + 1
}

pub struct CompileFailure {
    /// Fase donde se detuvo la compilación: "léxico", "sintáctico" o "semántico"
    pub phase: &'static str,
    pub messages: Vec<String>,
}

/// Ejecuta todas las fases sobre el programa fuente. Solo genera las salidas
/// .tm y .ci si no hubo errores (equivalente a la bandera Error de TINY).
pub fn compile(source: &str, codefile: &str) -> Result<CompileOutput, CompileFailure> {
    let (tokens, lex_errors) = analyze(source);
    if !lex_errors.is_empty() {
        return Err(CompileFailure {
            phase: "léxico",
            messages: lex_errors
                .iter()
                .map(|e| format!("{} ({}:{})", e.message, e.line, e.column))
                .collect(),
        });
    }

    let (ast, syntax_errors) = build_ast_from_tokens(&tokens);
    if !syntax_errors.is_empty() {
        return Err(CompileFailure {
            phase: "sintáctico",
            messages: syntax_errors
                .iter()
                .map(|e| format!("{} ({}:{})", e.message, e.line, e.column))
                .collect(),
        });
    }

    let semantic = SemanticAnalyzer::analyze_with_details(&ast);
    let (semantic_errors, symbols) = (semantic.errors, semantic.symbols);
    if !semantic_errors.is_empty() {
        return Err(CompileFailure {
            phase: "semántico",
            messages: semantic_errors
                .iter()
                .map(|e| format!("{} ({}:{})", e.message, e.line, e.column))
                .collect(),
        });
    }

    let (tm_code, gen_tree) = cgen::code_gen(&ast, &symbols, codefile);
    let ci_code = intermedio::generar_codigo_intermedio(&ast);
    Ok(CompileOutput {
        tm_code,
        ci_code,
        symbols,
        gen_tree,
    })
}
