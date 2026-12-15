# Entrega final: del árbol semántico a la ejecución en TM

## 1. Qué se agregó

| Archivo (Rust) | Equivale a (TINY) | Responsabilidad |
|---|---|---|
| `src/compiler/codegen/code.rs` | `code.h` + `code.c` | Registros (`pc=7`, `mp=6`, `gp=5`, `ac=0`, `ac1=1`) y funciones `emit_comment`, `emit_ro`, `emit_rm`, `emit_skip`, `emit_backup`, `emit_restore`, `emit_rm_abs`. |
| `src/compiler/codegen/cgen.rs` | `cgen.h` + `cgen.c` | `code_gen`: recorre el árbol validado (`c_gen`, `gen_stmt`, `gen_exp`) y decide qué instrucciones TM emitir. |
| `src/compiler/codegen/intermedio.rs` | `intermedio.c` | `generar_codigo_intermedio`: código de tres direcciones (`.ci`) con temporales `t1..` y etiquetas `L1..`. |
| `src/compiler/codegen/tm.rs` | `tm.c` | Simulador: carga el texto del `.tm` y lo ejecuta (`step`, `run`). |
| `src/compiler/codegen/mod.rs` | `main.c` | `compile`: léxico → sintáctico → semántico y, solo si no hay errores, genera `.tm` y `.ci`. |
| `src/ui/panels/tm_panel.rs` | — | Áreas **Generación TM**, **Código Intermedio** (.tm), **Código 3 Direcciones** (.ci), **Ejecución TM** y **Memoria y Traza TM**, más la barra de controles de la TM. |
| `src/ui/menu/tm_actions.rs` | — | Acciones *Compilar* (Ctrl+B), *Ejecutar en TM* (Ctrl+R) y *Paso*; el botón *Atrás* está en el panel. |

## 1.1 Pestañas que muestran el procedimiento

| Pestaña | Qué muestra | Equivalente en tm.c / TINY |
|---|---|---|
| **Generación TM** (panel derecho) | Árbol del recorrido de `code_gen`: en cada nodo la regla aplicada (AssignK, OpK, IfK, ...), las instrucciones `TM` que produjo y las notas `↳` de `emitSkip` / `emitBackup` / `emitRestore` / `emitRM_Abs` con el cálculo del desplazamiento (`destino - (posición + 1)`). Doble clic lleva a la línea del fuente. | Comentarios `-> assign`, `<- assign` de cgen.c con TraceCode |
| **Código Intermedio** | Listado `.tm` coloreado; durante la ejecución paso a paso se resalta la instrucción siguiente. | comando `i` |
| **Código 3 Direcciones** | Archivo `.ci`. | comando `v` |
| **Barra de la TM** (sobre las pestañas inferiores) | Estado, campo `IN` y botones Ejecutar, Atrás, Paso, Continuar, Detener; visible desde cualquier pestaña. | comandos `g` y `s` |
| **Ejecución TM** (panel inferior) | Consola con `IN>` y lo que escribe `OUT`. | — |
| **Memoria y Traza TM**, mitad izquierda | Registros (`ac`, `ac1`, `gp`, `mp`, `pc`), variables con su dirección `dMem[n]` y temporales usados desde `mp` hacia atrás (`0(6)`, `-1(6)`…). | comandos `r` y `d` |
| **Memoria y Traza TM**, mitad derecha | Cada instrucción ejecutada y su efecto: `reg[0] = 5 * 4 = 20`, `dMem[2] (fact) = reg[0] = 20`, `reg[0] = 3 <= 0? no → sigue`, `salta a la instrucción 12`. | comando `t` (trace) |

El `.tm` y el `.ci` salen por caminos paralelos desde el mismo árbol: el `.ci` no es la entrada de la TM.
El simulador lee el archivo `.tm` escrito en disco, no el fuente ni el `.ci`.

## 2. Correspondencia entre nodos del árbol C-- y la TM

| Nodo C-- | Nodo TINY | Instrucciones TM |
|---|---|---|
| `VariableDeclaration` | — (tabla de símbolos) | Ninguna: la variable ocupa `dMem[offset + 1]`, relativo a `gp`. El offset es el de la tabla de símbolos (*Hash Table*), que empieza en 0; `dMem[0]` lo reserva la TM. |
| `Assignment` | `AssignK` | expresión en `ac`; `ST 0,dir(5)` |
| `Input` (`cin >> x`) | `ReadK` | `IN 0,0,0`; `ST 0,dir(5)` |
| `Output` (`cout << ...`) | `WriteK` | `OUT` por cada expresión; `LDC`+`OUTC` por cada carácter de una cadena; `OUTC 10` al final |
| `Selection` (if/else) | `IfK` | `JEQ` al else (rellenado con `emit_backup`), `LDA 7,..` al final |
| `Iteration` (while) | — | prueba, `JEQ` a la salida, cuerpo, `LDA 7,..` de regreso |
| `Repetition` (do..until) | `RepeatK` | cuerpo, prueba, `JEQ` de regreso |
| `Repetition` (do..while) | — | cuerpo, prueba, `JNE` de regreso |
| `number`, `bool` | `ConstK` | `LDC 0,valor(0)` (true=1, false=0) |
| `id` | `IdK` | `LD 0,dir(5)` |
| `AddOp`, `MulOp` | `OpK` | izquierda → `ST 0,tmp(6)`; derecha en `ac`; `LD 1,tmp(6)`; `ADD/SUB/MUL/DIV` |
| `Relational(<,<=,>,>=,==,!=)` | `OpK` (LT, EQ) | `SUB` + `JLT/JLE/JGT/JGE/JEQ/JNE 0,2(7)` + `LDC 0/1` |
| `LogicalAnd`, `LogicalOr` | — | cortocircuito con `JEQ`/`JNE` |
| `Not` | — | `JEQ 0,2(7)` + `LDC 0/1` |
| `Negate` (`-x`) | — | `LDC 1,0(0)`; `SUB 0,1,0` (`-5` literal → `LDC 0,-5(0)`) |
| `Power` (`a ^ b`) | — | ciclo de multiplicaciones con tres temporales en `mp` |
| `MulOp(%)` | — | `a - (a DIVI b) * b` |
| `Prefix/Postfix(++,--)` | — | `LD`; `LDA 0,±1(0)`; `ST` |

Ejemplo (`fact = fact * x`, igual que en el PDF de referencia):

```
LD   0,2(5)   load id value fact
ST   0,0(6)   op: push left
LD   0,1(5)   load id value x
LD   1,0(6)   op: load left
MUL  0,1,0    op *
ST   0,2(5)   assign: store fact
```

## 3. Diferencias con la TM original (adaptaciones del proyecto)

C-- tiene variables `float` y cadenas en `cout`, que la TM de Louden no maneja. Se adaptó así:

- Registros y memoria guardan números reales; `LDC` acepta constantes reales (`LDC 0,0.05(0)`).
- `DIVI r,s,t`: división entera (truncada) para `int / int`. `DIV` es división real.
- `OUTC r,0,0`: imprime el carácter cuyo código está en `reg[r]` (cadenas de `cout`).
- `OUT` imprime el número sin salto de línea; cada `cout` termina con `OUTC 10`.
- Memoria de instrucciones ampliada a 4096 posiciones (datos: 1024).
- `IN` no congela la interfaz: la simulación se pausa hasta que se escribe el valor en el campo *IN* de la barra. *Atrás* recarga el `.tm` y re-ejecuta hasta el paso anterior con los mismos datos (la TM es determinista).

## 4. Construcciones no soportadas

- Arreglos, funciones y `for`/`switch` (no forman parte de la gramática).
- El exponente de `^` debe ser un entero mayor o igual a 0 (exponente negativo o real no se calcula).
- Las cadenas solo pueden aparecer en `cout`.
- `cin` lee siempre un número (para `bool` se escribe 1 o 0).

## 5. Cómo demostrar cada programa (paso 1 a 7 del PDF)

1. Abrir el programa (`File > Open`) o escribirlo.
2. **Compilar**: botón ⚙ o `Ctrl+B`. Se llenan las pestañas *Lexic*, *Syntax* (árbol), *Semantic* y *Hash Table*.
3. El árbol válido se ve en *Syntax*/*Semantic*; los errores en las pestañas de errores. Si hay errores **no se genera código**.
4. Se escriben `programa.tm` y `programa.ci` junto al fuente.
5. Pestaña **Código Intermedio**: listado del `.tm` con dirección, opcode y operandos en colores. *Código 3 Direcciones* muestra el `.ci`.
6. **Ejecutar**: botón ▶ o `Ctrl+R`. Si el fuente cambió, recompila antes. Cada `IN` pide el dato en la consola.
   Para mostrar el procedimiento: **⏭ Paso** ejecuta una instrucción y la resalta en *Código Intermedio*; **⏩ Continuar** sigue hasta el próximo `IN` o `HALT`; **⏮ Atrás** regresa una; la pestaña **Memoria y Traza TM** explica cada instrucción ejecutada.
   Para explicar cómo se generó el código: pestaña **Generación TM** (por ejemplo, abrir un `Selection` y ver cómo se reserva la posición del `JEQ` y luego se rellena).
7. Comprobar el resultado en **Ejecución TM**; **Memoria y Traza TM** muestra registros, variables y temporales.

## 6. Ejercicios del Grupo 8 (`ejemplos/grupo8/`)

| # | Archivo | Tipo | Entrada de prueba | Salida esperada |
|---|---|---|---|---|
| 1 | `ej1_cambio.c--` | secuencial | 37.5, 100 | `Cambio a entregar: 62.5` |
| 2 | `ej2_expresion.c--` | selectivo | 2, 3 | `= 81` / `Satisfacen la expresion = 1` |
|   |   |   | 5, 5 | `= 700` / `No satisfacen la expresion = 0` |
| 3 | `ej3_descuento.c--` | selectivo | 400 / 1000 / 2000 / 10000 / 20000 | pagar 400 / 950 / 1780 / 8200 / 15000 |
| 4 | `ej4_ceros.c--` | repetitivo (`while`) | 3 0 5 0 0 8 -1 | `Cantidad de ceros: 3` |
| 5 | `ej5_vinos.c--` | repetitivo (`while` + `do..until`) | N=3 y 5 litros por año | totales por tipo, por año, año con más tipo 2 y año sin tipo 3 |

Datos del ejercicio 5: `3`, luego `10 20 30 40 50`, `11 25 0 41 51`, `12 22 33 44 55`.
Resultado: totales por año 150, 128, 166; totales por tipo 33, 67, 63, 125, 156; mayor tipo 2 en el año 2 (25 litros); año 2 sin producción de tipo 3.

Todas estas ejecuciones están automatizadas en `src/tests/codegen.rs` (`cargo test`).
