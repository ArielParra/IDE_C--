use crate::compiler::codegen::compile;
use crate::compiler::codegen::tm::{StepResult, TmMachine};

/// Compila el fuente, carga el .tm generado en la TM y lo ejecuta con las entradas dadas.
fn run(source: &str, inputs: &[f64]) -> String {
    let output = match compile(source, "prueba.tm") {
        Ok(output) => output,
        Err(failure) => panic!("Fallo {}: {:?}", failure.phase, failure.messages),
    };
    let mut machine = TmMachine::load(&output.tm_code).expect("el .tm generado debe cargarse");
    for value in inputs {
        machine.provide_input(*value);
    }
    let result = machine.run(5_000_000);
    assert_eq!(result, StepResult::Halt, "salida parcial: {}", machine.take_output());
    machine.take_output()
}

#[test]
fn test_tiny_factorial_equivalent() {
    let code = "main { int x, fact; cin >> x; if 0 < x { fact = 1; do { fact = fact * x; x = x - 1; } until x == 0 cout << fact; } }";
    assert_eq!(run(code, &[5.0]), "120\n");
}

#[test]
fn test_assignment_uses_symbol_table_addresses() {
    let code = "main { int x, fact; x = 3; fact = 2; fact = fact * x; cout << fact; }";
    let output = compile(code, "prueba.tm").ok().unwrap();
    assert!(output.tm_code.contains("ST  0,1(5)"), "{}", output.tm_code);
    assert!(output.tm_code.contains("ST  0,2(5)"), "{}", output.tm_code);
    assert!(output.tm_code.contains("MUL  0,1,0"), "{}", output.tm_code);
    assert_eq!(run(code, &[]), "6\n");
}

#[test]
fn test_arithmetic_precedence_division_and_modulo() {
    let code = "main { int a; float b; a = 7 / 2 + 10 % 4 * 3; b = 7 / 2.0; cout << a << \" \" << b; }";
    assert_eq!(run(code, &[]), "9 3.5\n");
}

#[test]
fn test_power_unary_minus_and_increments() {
    let code = "main { int a, b, c; a = 2 ^ 10; b = -a + 1; c = 5; c++; ++c; b = c--; cout << a << \",\" << b << \",\" << c; }";
    assert_eq!(run(code, &[]), "1024,7,6\n");
}

#[test]
fn test_logical_operators_and_relationals() {
    let code = "main { int x; bool r; x = 5; r = x > 3 && x <= 5 || !(x != 5); \
        if r { cout << 1; } else { cout << 0; } \
        if x < 0 || x >= 10 { cout << 1; } else { cout << 0; } }";
    assert_eq!(run(code, &[]), "1\n0\n");
}

#[test]
fn test_while_and_do_while_loops() {
    let code = "main { int i, s; i = 1; s = 0; while i <= 10 { s = s + i; i++; } \
        do { s = s - 1; } while s > 50 cout << s; }";
    assert_eq!(run(code, &[]), "50\n");
}

#[test]
fn test_block_scoped_variables_get_their_own_memory() {
    let code = "main { int x; x = 1; if true { int x; x = 9; cout << x; } cout << x; }";
    assert_eq!(run(code, &[]), "9\n1\n");
}

#[test]
fn test_semantic_errors_prevent_code_generation() {
    let code = "main { int x; x = 1.5; }";
    let failure = compile(code, "prueba.tm").err().expect("debe fallar");
    assert_eq!(failure.phase, "semántico");
}

#[test]
fn test_three_address_code_is_generated() {
    let code = "main { int x, fact; cin >> x; fact = fact * x; }";
    let code = code.replace("fact = fact * x;", "fact = 1; fact = fact * x;");
    let output = compile(&code, "prueba.tm").ok().unwrap();
    assert!(output.ci_code.contains("read x"), "{}", output.ci_code);
    assert!(output.ci_code.contains("t1 = fact * x"), "{}", output.ci_code);
    assert!(output.ci_code.contains("fact = t1"), "{}", output.ci_code);
}

#[test]
fn test_tm_rejects_illegal_opcode() {
    assert!(TmMachine::load("  0:  FOO  0,0,0").is_err());
}

// ---------------- Ejercicios del Grupo 8 ----------------

#[test]
fn test_grupo8_ej1_cambio() {
    let code = include_str!("../../ejemplos/grupo8/ej1_cambio.c--");
    assert_eq!(run(code, &[37.5, 100.0]), "Cambio a entregar: 62.5\n");
}

#[test]
fn test_grupo8_ej2_expresion() {
    let code = include_str!("../../ejemplos/grupo8/ej2_expresion.c--");
    // 2^3 + 3^4 - 2*2^2 = 8 + 81 - 8 = 81
    assert_eq!(run(code, &[2.0, 3.0]), "P^3 + Q^4 - 2*P^2 = 81\nSatisfacen la expresion = 1\n");
    // 5^3 + 5^4 - 2*5^2 = 125 + 625 - 50 = 700
    assert_eq!(run(code, &[5.0, 5.0]), "P^3 + Q^4 - 2*P^2 = 700\nNo satisfacen la expresion = 0\n");
}

#[test]
fn test_grupo8_ej3_descuento() {
    let code = include_str!("../../ejemplos/grupo8/ej3_descuento.c--");
    assert_eq!(run(code, &[400.0]), "Descuento: 0\nTotal a pagar: 400\n");
    assert_eq!(run(code, &[1000.0]), "Descuento: 50\nTotal a pagar: 950\n");
    assert_eq!(run(code, &[2000.0]), "Descuento: 220\nTotal a pagar: 1780\n");
    assert_eq!(run(code, &[10000.0]), "Descuento: 1800\nTotal a pagar: 8200\n");
    assert_eq!(run(code, &[20000.0]), "Descuento: 5000\nTotal a pagar: 15000\n");
}

#[test]
fn test_grupo8_ej4_ceros() {
    let code = include_str!("../../ejemplos/grupo8/ej4_ceros.c--");
    assert_eq!(run(code, &[3.0, 0.0, 5.0, 0.0, 0.0, 8.0, -1.0]), "Cantidad de ceros: 3\n");
    assert_eq!(run(code, &[-1.0]), "Cantidad de ceros: 0\n");
}

#[test]
fn test_grupo8_ej5_vinos() {
    let code = include_str!("../../ejemplos/grupo8/ej5_vinos.c--");
    let inputs = [
        3.0, // N anios
        10.0, 20.0, 30.0, 40.0, 50.0, // anio 1
        11.0, 25.0, 0.0, 41.0, 51.0, // anio 2
        12.0, 22.0, 33.0, 44.0, 55.0, // anio 3
    ];
    let expected = "b) Total producido en el anio 1: 150\n\
                    b) Total producido en el anio 2: 128\n\
                    b) Total producido en el anio 3: 166\n\
                    a) Total tipo 1: 33\n\
                    a) Total tipo 2: 67\n\
                    a) Total tipo 3: 63\n\
                    a) Total tipo 4: 125\n\
                    a) Total tipo 5: 156\n\
                    c) Anio con mayor produccion de tipo 2: 2 con 25 litros\n\
                    d) Anio sin produccion de tipo 3: 2\n";
    assert_eq!(run(code, &inputs), expected);
}

#[test]
fn test_step_by_step_trace_describes_each_instruction() {
    let output = compile("main { int x; x = 4; if x > 3 { x = x * 5; } cout << x; }", "p.tm").ok().unwrap();
    let mut machine = TmMachine::load(&output.tm_code).unwrap();
    machine.var_names.insert(1, "x".into());
    let mut effects = Vec::new();
    loop {
        let result = machine.step();
        effects.push(machine.last_effect.clone());
        if result != StepResult::Okay {
            assert_eq!(result, StepResult::Halt);
            break;
        }
    }
    assert!(effects.iter().any(|e| e == "dMem[1] (x) = reg[0] = 4"), "{:?}", effects);
    assert!(effects.iter().any(|e| e == "reg[0] = 4 * 5 = 20"), "{:?}", effects);
    assert!(effects.iter().any(|e| e.contains("> 0? sí → salta a")), "{:?}", effects);
    assert_eq!(machine.take_output(), "20\n");
}

#[test]
fn test_generation_tree_explains_nodes_and_backpatching() {
    let output = compile("main { int x; x = 1; if x > 0 { x = 2; } else { x = 3; } }", "p.tm").ok().unwrap();
    fn labels(node: &crate::models::ast::AstNode, out: &mut Vec<String>) {
        out.push(node.label.clone());
        for child in &node.children {
            labels(child, out);
        }
    }
    let mut all = Vec::new();
    labels(&output.gen_tree, &mut all);
    assert!(all.iter().any(|l| l.starts_with("Assignment x — AssignK")), "{:?}", all);
    assert!(all.iter().any(|l| l.starts_with("↳ emitSkip: reserva la posición")), "{:?}", all);
    assert!(all.iter().any(|l| l.starts_with("TM ") && l.contains("JEQ") && l.ends_with("(relleno de salto)")), "{:?}", all);
}

#[test]
fn test_tm_tracks_temporaries_written_from_mp_downwards() {
    let output = compile(include_str!("../../ejemplos/grupo8/ej2_expresion.c--"), "p.tm").ok().unwrap();
    let mut machine = TmMachine::load(&output.tm_code).unwrap();
    for symbol in &output.symbols {
        machine.var_names.insert(crate::compiler::codegen::tm_address(symbol), symbol.name.clone());
    }
    machine.provide_input(2.0);
    machine.provide_input(3.0);
    assert_eq!(machine.run(5_000_000), StepResult::Halt);
    // 2^3 + 3^4 - 2*2^2: el temporal más profundo es -4(6) = dMem[1019]
    assert_eq!(machine.temp_floor, Some(1019));
}
