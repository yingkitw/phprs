//! Function Compilation
//!
//! Handles compilation of PHP function definitions and closures

use super::context::CompileContext;
use super::statement::parse_statement_block;
use crate::engine::lexer::{Lexer, Token, TokenType};
use crate::engine::types::Val;
use crate::engine::vm::opcodes::Opcode;

use std::sync::atomic::{AtomicU64, Ordering};

/// Global counter for generating unique closure names
static CLOSURE_COUNTER: AtomicU64 = AtomicU64::new(0);

fn is_punct(token: &Token, ch: &str) -> bool {
    token.token_type == TokenType::T_STRING && token.value.as_ref().map(|s| s.as_str()) == Some(ch)
}

fn is_union_sep(token: &Token) -> bool {
    token.token_type == TokenType::T_STRING && token.value.as_ref().map(|s| s.as_str()) == Some("|")
}

fn is_intersection_sep(token: &Token) -> bool {
    token.token_type == TokenType::T_AMPERSAND_FOLLOWED_BY_VAR_OR_VARARG
        && token.value.as_ref().map(|s| s.as_str()) == Some("&")
}

/// Check if a token is a type hint keyword
fn is_type_hint(token: &Token) -> bool {
    if token.token_type == TokenType::T_STRING
        && let Some(ref val) = token.value
    {
        return matches!(
            val.as_str(),
            "int"
                | "string"
                | "float"
                | "bool"
                | "array"
                | "object"
                | "mixed"
                | "void"
                | "never"
                | "self"
                | "static"
                | "parent"
                | "iterable"
        );
    }
    token.token_type == TokenType::T_ARRAY || token.token_type == TokenType::T_CALLABLE
}

/// A promoted constructor parameter (`public string $name` inside
/// `__construct`): the property visibility plus the `readonly` flag.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PromotedParam {
    pub visibility: crate::engine::types::Visibility,
    pub is_readonly: bool,
}

/// Parsed parameter list for a user-defined function: `param_names`,
/// `variadic_param_name` (`...$rest`), `ref_flags` (pass-by-reference
/// for each param), `param_defaults` — one entry per parameter,
/// `Some(val)` when the parameter was declared with a (compile-time
/// constant) default value — and `promoted` (constructor property
/// promotion), one entry per parameter: `Some(PromotedParam)` when the
/// parameter carried a visibility modifier.
pub(crate) type ParamList = (
    Vec<String>,
    Option<String>,
    Vec<bool>,
    Vec<Option<crate::engine::types::Val>>,
    Vec<Option<PromotedParam>>,
);

/// Parse parameter list (the opening '(' has already been consumed)
pub(crate) fn parse_params(
    lexer: &mut Lexer,
    context: &mut CompileContext,
) -> Result<ParamList, String> {
    let mut params = Vec::new();
    let mut ref_flags = Vec::new();
    let mut param_defaults: Vec<Option<crate::engine::types::Val>> = Vec::new();
    let mut promoted: Vec<Option<PromotedParam>> = Vec::new();
    let mut variadic = None;
    let mut current_token = lexer.next_token()?;

    if is_punct(&current_token, ")") {
        return Ok((params, variadic, ref_flags, param_defaults, promoted));
    }

    loop {
        // Constructor property promotion modifiers (PHP 8.0): visibility
        // and `readonly` in either order, before the type hint.
        let mut promoted_visibility: Option<crate::engine::types::Visibility> = None;
        let mut promoted_readonly = false;
        for _ in 0..2 {
            match current_token.token_type {
                TokenType::T_PUBLIC if promoted_visibility.is_none() => {
                    promoted_visibility = Some(crate::engine::types::Visibility::Public);
                    current_token = lexer.next_token()?;
                }
                TokenType::T_PROTECTED if promoted_visibility.is_none() => {
                    promoted_visibility = Some(crate::engine::types::Visibility::Protected);
                    current_token = lexer.next_token()?;
                }
                TokenType::T_PRIVATE if promoted_visibility.is_none() => {
                    promoted_visibility = Some(crate::engine::types::Visibility::Private);
                    current_token = lexer.next_token()?;
                }
                TokenType::T_READONLY if !promoted_readonly => {
                    promoted_readonly = true;
                    current_token = lexer.next_token()?;
                }
                _ => break,
            }
        }
        if promoted_readonly && promoted_visibility.is_none() {
            return Err("Cannot use readonly modifier on a non-promoted parameter".to_string());
        }
        promoted.push(promoted_visibility.map(|visibility| PromotedParam {
            visibility,
            is_readonly: promoted_readonly,
        }));
        // Skip nullable type hint: ?type
        if is_punct(&current_token, "?") {
            current_token = lexer.next_token()?;
        }

        // Skip type hint: int, string, float, bool, array, etc.
        // Also handles union types (int|string) and intersection types (Countable&ArrayAccess)
        if is_type_hint(&current_token) || current_token.token_type == TokenType::T_STRING {
            current_token = lexer.next_token()?;
            while is_union_sep(&current_token) || is_intersection_sep(&current_token) {
                current_token = lexer.next_token()?; // skip | or &
                if is_punct(&current_token, "?") {
                    current_token = lexer.next_token()?;
                }
                if is_type_hint(&current_token) || current_token.token_type == TokenType::T_STRING {
                    current_token = lexer.next_token()?;
                }
            }
        }

        // Check for variadic: ...$param
        let is_variadic = if current_token.token_type == TokenType::T_ELLIPSIS {
            current_token = lexer.next_token()?;
            true
        } else {
            false
        };

        // Pass-by-reference: &$param
        let is_ref = if current_token.token_type == TokenType::T_AMPERSAND_FOLLOWED_BY_VAR_OR_VARARG
        {
            current_token = lexer.next_token()?;
            true
        } else {
            false
        };

        if current_token.token_type != TokenType::T_VARIABLE {
            return Err(format!(
                "Expected variable parameter in function definition, got {:?}",
                current_token.token_type
            ));
        }

        let param_name = current_token.value.as_ref().unwrap().as_str();

        if is_variadic {
            if promoted.last().map(|p| p.is_some()).unwrap_or(false) {
                return Err("Cannot declare promoted property in a variadic parameter".to_string());
            }
            variadic = Some(param_name.to_string());
            params.push(param_name.to_string());
            ref_flags.push(is_ref);
            current_token = lexer.next_token()?;
            // Variadic must be the last parameter
            if is_punct(&current_token, ",") {
                return Err("Variadic parameter must be the last parameter".to_string());
            }
            if !is_punct(&current_token, ")") {
                return Err("Expected ')' after variadic parameter".to_string());
            }
            break;
        }

        params.push(param_name.to_string());
        ref_flags.push(is_ref);

        current_token = lexer.next_token()?;

        // Capture default value assignment: `$param = <const expr>`. The
        // expression is evaluated at compile time into a materialized Val (via
        // the same scratch-context evaluation used for class member defaults),
        // so only constant expressions are supported.
        let default_val = if current_token.token_type == TokenType::T_EQUAL {
            let (val, next_token) = super::const_eval::eval_class_default_expr(lexer, context)?;
            current_token = next_token;
            Some(val)
        } else {
            None
        };
        param_defaults.push(default_val);

        if is_punct(&current_token, ")") {
            break;
        }

        if !is_punct(&current_token, ",") {
            return Err("Expected ',' or ')' after parameter".to_string());
        }

        current_token = lexer.next_token()?;
        if is_punct(&current_token, ")") {
            // PHP 8.0 trailing comma in a parameter list
            break;
        }
    }

    Ok((params, variadic, ref_flags, param_defaults, promoted))
}

/// Skip return type declaration after ')' if present: ): type
/// Returns the next meaningful token (either '{' or whatever follows)
pub(crate) fn skip_return_type(lexer: &mut Lexer) -> Result<Token, String> {
    let token = lexer.next_token()?;
    if is_punct(&token, ":") {
        let mut type_token = lexer.next_token()?;
        // Handle nullable return type: ?type
        if is_punct(&type_token, "?") {
            type_token = lexer.next_token()?;
        }
        // Skip the first type token
        if is_type_hint(&type_token) || type_token.token_type == TokenType::T_STRING {
            type_token = lexer.next_token()?;
        }
        // Handle union/intersection return types
        while is_union_sep(&type_token) || is_intersection_sep(&type_token) {
            type_token = lexer.next_token()?; // skip | or &
            if is_punct(&type_token, "?") {
                type_token = lexer.next_token()?;
            }
            if is_type_hint(&type_token) || type_token.token_type == TokenType::T_STRING {
                type_token = lexer.next_token()?;
            }
        }
        Ok(type_token)
    } else {
        Ok(token)
    }
}

/// Parse `use ($var1, $var2, ...)` clause for closures
/// Returns list of captured variable names
fn parse_use_clause(lexer: &mut Lexer) -> Result<Vec<String>, String> {
    let mut captures = Vec::new();
    let paren = lexer.next_token()?;
    if !is_punct(&paren, "(") {
        return Err("Expected '(' after 'use'".to_string());
    }

    let mut current_token = lexer.next_token()?;
    if is_punct(&current_token, ")") {
        return Ok(captures);
    }

    loop {
        if current_token.token_type != TokenType::T_VARIABLE {
            return Err("Expected variable in use clause".to_string());
        }
        captures.push(current_token.value.as_ref().unwrap().as_str().to_string());

        current_token = lexer.next_token()?;
        if is_punct(&current_token, ")") {
            break;
        }
        if !is_punct(&current_token, ",") {
            return Err("Expected ',' or ')' in use clause".to_string());
        }
        current_token = lexer.next_token()?;
    }

    Ok(captures)
}

/// Compile function body into a separate context and return the finalized OpArray
/// Handles optional return type declaration before the opening brace
fn compile_function_body(
    lexer: &mut Lexer,
    context: &CompileContext,
    function_name: &str,
    lineno: u32,
) -> Result<crate::engine::vm::OpArray, String> {
    let mut func_context = CompileContext::new();
    func_context.set_filename(context.filename.as_deref().unwrap_or(""));
    func_context.set_line(lineno);
    func_context.op_array.function_name = Some(function_name.to_string());

    // Skip optional return type declaration (: type) and find '{'
    let brace_token = skip_return_type(lexer)?;
    if !is_punct(&brace_token, "{") {
        return Err("Expected '{' after function parameters".to_string());
    }

    parse_statement_block(lexer, &mut func_context)?;
    // Generators no longer collect yielded values into an array — they emit
    // Yield opcodes that suspend execution. The implicit return at the end
    // of the function body handles generator completion.
    Ok(func_context.finalize())
}

/// Compile function definition: function name($param1, $param2) { body }
pub fn compile_function(lexer: &mut Lexer, context: &mut CompileContext) -> Result<Token, String> {
    let name_token = lexer.next_token()?;

    // If the next token is '(' — this is a closure used as a statement (rare but valid)
    if is_punct(&name_token, "(") {
        let (_val, next_token) = compile_closure_inner(lexer, context, name_token.lineno)?;
        return Ok(next_token);
    }

    if name_token.token_type != TokenType::T_STRING {
        return Err("Expected function name after 'function'".to_string());
    }

    let function_name = name_token.value.as_ref().unwrap().as_str();

    let paren_token = lexer.next_token()?;
    if !is_punct(&paren_token, "(") {
        return Err("Expected '(' after function name".to_string());
    }

    let params = parse_params(lexer, context)?;
    if params.4.iter().any(|p| p.is_some()) {
        return Err(format!(
            "Cannot declare promoted property in function {function_name}() — promotion is only allowed in __construct"
        ));
    }
    let mut func_op_array =
        compile_function_body(lexer, context, function_name, name_token.lineno)?;
    // Store param names so the VM can bind arguments
    func_op_array.vars = params
        .0
        .iter()
        .map(|p| crate::engine::vm::var_ref(p))
        .collect();
    func_op_array.variadic_param = params.1;
    func_op_array.ref_params = params.2;
    func_op_array.param_defaults = params.3;

    context
        .function_table
        .store_function(function_name, func_op_array);

    lexer.next_token()
}

/// Compile a closure expression: function($params) use ($captures) { body }
/// Called from expression parser when `function` keyword is encountered in expression position.
/// Returns (Val referencing the closure name, next Token)
pub fn compile_closure(
    lexer: &mut Lexer,
    context: &mut CompileContext,
) -> Result<(Val, Token), String> {
    // The 'function' keyword has been consumed. Next should be '('
    let paren_token = lexer.next_token()?;
    if !is_punct(&paren_token, "(") {
        return Err("Expected '(' after 'function' in closure".to_string());
    }
    compile_closure_inner(lexer, context, paren_token.lineno)
}

/// Inner closure compilation — '(' has been consumed
fn compile_closure_inner(
    lexer: &mut Lexer,
    context: &mut CompileContext,
    lineno: u32,
) -> Result<(Val, Token), String> {
    let params = parse_params(lexer, context)?;
    if params.4.iter().any(|p| p.is_some()) {
        return Err(
            "Cannot declare promoted property in a closure — promotion is only allowed in __construct"
                .to_string(),
        );
    }

    // After params, we may see: `: returnType`, `use (...)`, or `{`
    let mut next = lexer.next_token()?;

    // Skip optional return type declaration
    if is_punct(&next, ":") {
        let type_token = lexer.next_token()?;
        if is_punct(&type_token, "?") {
            let _actual_type = lexer.next_token()?;
        }
        next = lexer.next_token()?;
    }

    // Check for `use` clause
    let captures = if next.token_type == TokenType::T_USE {
        let caps = parse_use_clause(lexer)?;
        next = lexer.next_token()?;
        caps
    } else {
        Vec::new()
    };

    if !is_punct(&next, "{") {
        return Err(format!(
            "Expected '{{' in closure, got {:?}",
            next.token_type
        ));
    }

    let closure_name = format!(
        "__closure_{}",
        CLOSURE_COUNTER.fetch_add(1, Ordering::Relaxed)
    );
    let mut func_context = CompileContext::new();
    func_context.set_filename(context.filename.as_deref().unwrap_or(""));
    func_context.set_line(lineno);
    // A closure keeps the enclosing method's class scope: `self::` /
    // `parent::` inside the closure resolve to the same class.
    func_context.current_class = context.current_class.clone();
    func_context.parent_class = context.parent_class.clone();
    func_context.op_array.function_name = Some(closure_name.clone());
    func_context.op_array.vars = params
        .0
        .iter()
        .chain(captures.iter())
        .map(|p| crate::engine::vm::var_ref(p))
        .collect();
    func_context.op_array.captures = captures.clone();
    func_context.op_array.variadic_param = params.1;
    func_context.op_array.ref_params = params.2;

    parse_statement_block(lexer, &mut func_context)?;
    // Merge nested closure registrations — see compile_arrow_fn.
    let nested_ft = std::mem::take(&mut func_context.function_table);
    let func_op_array = func_context.finalize();
    context
        .function_table
        .store_function(&closure_name, func_op_array);
    context.function_table.merge(nested_ft);

    // Creation-time capture binding: these ops execute inline exactly where
    // the closure expression appears, copying the current outer values into
    // the capture registry (PHP: captures bind by value at creation).
    for cap in &captures {
        let cap_clean = cap.strip_prefix('$').unwrap_or(cap);
        context.emit_opcode(
            Opcode::BindCapture,
            crate::engine::facade::string_val(&closure_name),
            crate::engine::facade::string_val(cap_clean),
            crate::engine::vm::var_ref(cap_clean),
        );
    }

    let val = crate::engine::facade::string_val(&closure_name);
    let next_token = lexer.next_token()?;
    Ok((val, next_token))
}

/// Compile an arrow function: fn($params) => expr  (PHP 7.4+)
/// Desugars to a closure whose body is `return expr;` and whose captures are
/// every enclosing-scope variable the expression references (PHP: implicit
/// by-value capture at creation time).
pub fn compile_arrow_fn(
    lexer: &mut Lexer,
    context: &mut CompileContext,
) -> Result<(Val, Token), String> {
    // 'fn' consumed. Expect '('
    let paren_token = lexer.next_token()?;
    if !is_punct(&paren_token, "(") {
        return Err("Expected '(' after 'fn' in arrow function".to_string());
    }
    let lineno = paren_token.lineno;
    let params = parse_params(lexer, context)?;

    // Optional return type `: type`
    let mut next = lexer.next_token()?;
    if is_punct(&next, ":") {
        let type_token = lexer.next_token()?;
        if is_punct(&type_token, "?") {
            let _actual_type = lexer.next_token()?;
        }
        next = lexer.next_token()?;
    }
    if next.token_type != TokenType::T_DOUBLE_ARROW {
        return Err(format!(
            "Expected '=>' in arrow function, got {:?}",
            next.token_type
        ));
    }

    let closure_name = format!(
        "__closure_{}",
        CLOSURE_COUNTER.fetch_add(1, Ordering::Relaxed)
    );
    let mut func_context = CompileContext::new();
    func_context.set_filename(context.filename.as_deref().unwrap_or(""));
    func_context.set_line(lineno);
    func_context.current_class = context.current_class.clone();
    func_context.parent_class = context.parent_class.clone();
    func_context.op_array.function_name = Some(closure_name.clone());
    func_context.op_array.vars = params
        .0
        .iter()
        .map(|p| crate::engine::vm::var_ref(p))
        .collect();
    func_context.op_array.variadic_param = params.1;
    func_context.op_array.ref_params = params.2;

    // Body: a single expression, compiled as `return expr;`
    let peek = lexer.next_token()?;
    let (body_val, after) =
        crate::engine::compile::expression::operators::parse_ternary_expr_with_initial(
            lexer,
            &mut func_context,
            peek,
        )?;
    func_context.emit_opcode(
        Opcode::Return,
        body_val,
        crate::engine::facade::null_val(),
        crate::engine::facade::null_val(),
    );

    // Implicit captures: scan the compiled body for variable references.
    // Nested arrow fns contribute their BindCapture ops here, which correctly
    // re-capture the outer variable into the outer closure's scope.
    let param_names: std::collections::HashSet<String> = params
        .0
        .iter()
        .map(|p| p.strip_prefix('$').unwrap_or(p).to_string())
        .collect();
    const SUPERGLOBALS: &[&str] = &[
        "_GET", "_POST", "_SERVER", "_FILES", "_COOKIE", "_SESSION", "_REQUEST", "_ENV",
        "GLOBALS", "this",
    ];
    let mut captures: Vec<String> = Vec::new();
    for op in &func_context.op_array.ops {
        for operand in [&op.op1, &op.op2, &op.result] {
            if crate::engine::vm::execute_data::is_var_ref(operand)
                && let crate::engine::types::PhpValue::String(ref s) = operand.value
            {
                let name = s.as_str();
                if !param_names.contains(name)
                    && !SUPERGLOBALS.contains(&name)
                    && !captures.iter().any(|c| c == name)
                {
                    captures.push(name.to_string());
                }
            }
        }
    }
    for cap in &captures {
        func_context
            .op_array
            .vars
            .push(crate::engine::vm::var_ref(cap));
    }
    func_context.op_array.captures = captures.clone();

    // Nested closures/arrow fns compiled inside the body registered in the
    // throwaway context — merge them into the enclosing table or they are
    // unresolvable at runtime.
    let nested_ft = std::mem::take(&mut func_context.function_table);
    let func_op_array = func_context.finalize();
    context
        .function_table
        .store_function(&closure_name, func_op_array);
    context.function_table.merge(nested_ft);

    // Creation-time capture binding in the enclosing scope (same as closures).
    for cap in &captures {
        context.emit_opcode(
            Opcode::BindCapture,
            crate::engine::facade::string_val(&closure_name),
            crate::engine::facade::string_val(cap),
            crate::engine::vm::var_ref(cap),
        );
    }

    let val = crate::engine::facade::string_val(&closure_name);
    Ok((val, after))
}
