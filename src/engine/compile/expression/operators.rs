//! Operator expression parsing (logical, comparison, arithmetic chains)

use super::helpers::*;
use crate::engine::compile::context::CompileContext;
use crate::engine::facade;
use crate::engine::lexer::{Lexer, Token, TokenType};
use crate::engine::types::Val;
use crate::engine::vm::Opcode;

/// Parse ternary expression (condition ? true_expr : false_expr)
/// Also handles short ternary (expr ?: default)
pub(crate) fn parse_ternary_expr(
    lexer: &mut Lexer,
    context: &mut CompileContext,
) -> Result<(Val, Token), String> {
    let (condition, token) = parse_null_coalesce_expr(lexer, context)?;
    parse_ternary_tail(lexer, context, condition, token)
}

/// Parse a ternary/null-coalesce expression starting from a pre-consumed token.
pub(crate) fn parse_ternary_expr_with_initial(
    lexer: &mut Lexer,
    context: &mut CompileContext,
    initial: Token,
) -> Result<(Val, Token), String> {
    let (condition, token) = parse_null_coalesce_expr_with_initial(lexer, context, initial)?;
    parse_ternary_tail(lexer, context, condition, token)
}

fn parse_ternary_tail(
    lexer: &mut Lexer,
    context: &mut CompileContext,
    condition: Val,
    token: Token,
) -> Result<(Val, Token), String> {
    if !token_is_punct(&token, "?") {
        return Ok((condition, token));
    }

    // Peek at next token to distinguish short ternary (?:) from full ternary
    let peek = lexer.next_token()?;

    if token_is_punct(&peek, ":") {
        // Short ternary: expr ?: default
        let (fallback, after) = parse_ternary_expr(lexer, context)?;
        let slot = context.alloc_temp();
        // JmpNZ: if condition is truthy, jump to truthy path
        let jmp_idx = context.current_op_index();
        context.emit_opcode(
            Opcode::JmpNZ,
            facade::clone_val(&condition),
            facade::long_val(0), // jump offset; patched via update_jump_target
            facade::null_val(),
        );
        // Falsy path: store fallback in temp slot
        context.emit_opcode(
            Opcode::QmAssign,
            fallback,
            facade::null_val(),
            crate::engine::vm::temp_var_ref(slot),
        );
        let jmp_end_idx = context.current_op_index();
        context.emit_opcode(
            Opcode::Jmp,
            facade::long_val(0), // jump offset; patched via update_jump_target
            facade::null_val(),
            facade::null_val(),
        );
        // Truthy path: store condition in temp slot
        let truthy_idx = context.current_op_index();
        context.emit_opcode(
            Opcode::QmAssign,
            condition,
            facade::null_val(),
            crate::engine::vm::temp_var_ref(slot),
        );
        let after_idx = context.current_op_index();
        // Patch jumps (use extended_value, which is what the VM reads)
        context.update_jump_target(jmp_idx, truthy_idx as u32);
        context.update_jump_target(jmp_end_idx, after_idx as u32);
        return Ok((crate::engine::vm::temp_var_ref(slot), after));
    }

    // Full ternary: condition ? true_expr : false_expr
    // `peek` is the first token of the true expression — need to parse with it
    let (true_expr, colon_token) = parse_additive_expr_with_initial(lexer, context, peek)?;
    if !token_is_punct(&colon_token, ":") {
        return Err(format!(
            "Expected ':' in ternary expression, got {:?}",
            colon_token.token_type
        ));
    }
    let (false_expr, after) = parse_ternary_expr(lexer, context)?;

    let slot = context.alloc_temp();
    // JmpZ: if condition is falsy, jump to false path
    let jmp_idx = context.current_op_index();
    context.emit_opcode(
        Opcode::JmpZ,
        facade::clone_val(&condition),
        facade::long_val(0), // jump offset; patched via update_jump_target
        facade::null_val(),
    );
    // True path: store in temp slot
    context.emit_opcode(
        Opcode::QmAssign,
        true_expr,
        facade::null_val(),
        crate::engine::vm::temp_var_ref(slot),
    );
    let jmp_end_idx = context.current_op_index();
    context.emit_opcode(
        Opcode::Jmp,
        facade::long_val(0), // jump offset; patched via update_jump_target
        facade::null_val(),
        facade::null_val(),
    );
    // False path: store in temp slot
    let false_start = context.current_op_index();
    context.emit_opcode(
        Opcode::QmAssign,
        false_expr,
        facade::null_val(),
        crate::engine::vm::temp_var_ref(slot),
    );
    let after_idx = context.current_op_index();
    // Patch jumps (use extended_value, which is what the VM reads)
    context.update_jump_target(jmp_idx, false_start as u32);
    context.update_jump_target(jmp_end_idx, after_idx as u32);

    Ok((crate::engine::vm::temp_var_ref(slot), after))
}

/// Parse null coalescing expression (??)
fn parse_null_coalesce_expr(
    lexer: &mut Lexer,
    context: &mut CompileContext,
) -> Result<(Val, Token), String> {
    let (left, token) = parse_logical_xor_expr(lexer, context)?;
    parse_null_coalesce_tail(lexer, context, left, token)
}

fn parse_null_coalesce_expr_with_initial(
    lexer: &mut Lexer,
    context: &mut CompileContext,
    initial: Token,
) -> Result<(Val, Token), String> {
    let (left, token) = parse_logical_xor_expr_with_initial(lexer, context, initial)?;
    parse_null_coalesce_tail(lexer, context, left, token)
}

/// Parse `xor` expression (loose keyword operator, between `||` and `??`)
fn parse_logical_xor_expr(
    lexer: &mut Lexer,
    context: &mut CompileContext,
) -> Result<(Val, Token), String> {
    let (left, token) = parse_logical_or_expr(lexer, context)?;
    parse_logical_xor_tail(lexer, context, left, token)
}

fn parse_logical_xor_expr_with_initial(
    lexer: &mut Lexer,
    context: &mut CompileContext,
    initial: Token,
) -> Result<(Val, Token), String> {
    let (left, token) = parse_logical_or_expr_with_initial(lexer, context, initial)?;
    parse_logical_xor_tail(lexer, context, left, token)
}

fn parse_logical_xor_tail(
    lexer: &mut Lexer,
    context: &mut CompileContext,
    mut left: Val,
    mut token: Token,
) -> Result<(Val, Token), String> {
    while token_is_keyword(&token, "xor") {
        let (right, next_token) = parse_logical_or_expr(lexer, context)?;
        left = emit_logical_op(context, Opcode::BoolXor, left, right);
        token = next_token;
    }

    Ok((left, token))
}

fn parse_null_coalesce_tail(
    lexer: &mut Lexer,
    context: &mut CompileContext,
    left: Val,
    token: Token,
) -> Result<(Val, Token), String> {
    if token.token_type == TokenType::T_COALESCE {
        // Right-associative: parse right side as another null coalesce
        let (right, next_token) = parse_null_coalesce_expr(lexer, context)?;
        let slot = context.alloc_temp();
        context.emit_opcode(
            Opcode::Coalesce,
            left,
            right,
            crate::engine::vm::temp_var_ref(slot),
        );
        return Ok((crate::engine::vm::temp_var_ref(slot), next_token));
    }

    Ok((left, token))
}

/// Parse logical OR expression (||)
pub(crate) fn parse_logical_or_expr(
    lexer: &mut Lexer,
    context: &mut CompileContext,
) -> Result<(Val, Token), String> {
    let (left, token) = parse_logical_and_expr(lexer, context)?;
    parse_logical_or_tail(lexer, context, left, token)
}

fn parse_logical_or_expr_with_initial(
    lexer: &mut Lexer,
    context: &mut CompileContext,
    initial: Token,
) -> Result<(Val, Token), String> {
    let (left, token) = parse_logical_and_expr_with_initial(lexer, context, initial)?;
    parse_logical_or_tail(lexer, context, left, token)
}

fn parse_logical_or_tail(
    lexer: &mut Lexer,
    context: &mut CompileContext,
    mut left: Val,
    mut token: Token,
) -> Result<(Val, Token), String> {
    while token.token_type == TokenType::T_BOOLEAN_OR {
        let (right, next_token) = parse_logical_and_expr(lexer, context)?;
        left = emit_logical_op(context, Opcode::BoolOr, left, right);
        token = next_token;
    }

    Ok((left, token))
}

/// Parse logical AND expression (&&)
fn parse_logical_and_expr(
    lexer: &mut Lexer,
    context: &mut CompileContext,
) -> Result<(Val, Token), String> {
    let (left, token) = parse_bitwise_or_expr(lexer, context)?;
    parse_logical_and_tail(lexer, context, left, token)
}

fn parse_logical_and_expr_with_initial(
    lexer: &mut Lexer,
    context: &mut CompileContext,
    initial: Token,
) -> Result<(Val, Token), String> {
    let (left, token) = parse_bitwise_or_expr_with_initial(lexer, context, initial)?;
    parse_logical_and_tail(lexer, context, left, token)
}

fn parse_logical_and_tail(
    lexer: &mut Lexer,
    context: &mut CompileContext,
    mut left: Val,
    mut token: Token,
) -> Result<(Val, Token), String> {
    while token.token_type == TokenType::T_BOOLEAN_AND {
        let (right, next_token) = parse_bitwise_or_expr(lexer, context)?;
        left = emit_logical_op(context, Opcode::BoolAnd, left, right);
        token = next_token;
    }

    Ok((left, token))
}

// --- Bitwise levels (PHP precedence: | > ^ > &, all looser than comparison) ---

/// Parse bitwise OR expression (|)
fn parse_bitwise_or_expr(
    lexer: &mut Lexer,
    context: &mut CompileContext,
) -> Result<(Val, Token), String> {
    let (left, token) = parse_bitwise_xor_expr(lexer, context)?;
    parse_bitwise_or_tail(lexer, context, left, token)
}

fn parse_bitwise_or_expr_with_initial(
    lexer: &mut Lexer,
    context: &mut CompileContext,
    initial: Token,
) -> Result<(Val, Token), String> {
    let (left, token) = parse_bitwise_xor_expr_with_initial(lexer, context, initial)?;
    parse_bitwise_or_tail(lexer, context, left, token)
}

fn parse_bitwise_or_tail(
    lexer: &mut Lexer,
    context: &mut CompileContext,
    mut left: Val,
    mut token: Token,
) -> Result<(Val, Token), String> {
    while token_is_punct(&token, "|") {
        let (right, next_token) = parse_bitwise_xor_expr(lexer, context)?;
        left = emit_binary_op(context, Opcode::BwOr, left, right);
        token = next_token;
    }

    Ok((left, token))
}

/// Parse bitwise XOR expression (^)
fn parse_bitwise_xor_expr(
    lexer: &mut Lexer,
    context: &mut CompileContext,
) -> Result<(Val, Token), String> {
    let (left, token) = parse_bitwise_and_expr(lexer, context)?;
    parse_bitwise_xor_tail(lexer, context, left, token)
}

fn parse_bitwise_xor_expr_with_initial(
    lexer: &mut Lexer,
    context: &mut CompileContext,
    initial: Token,
) -> Result<(Val, Token), String> {
    let (left, token) = parse_bitwise_and_expr_with_initial(lexer, context, initial)?;
    parse_bitwise_xor_tail(lexer, context, left, token)
}

fn parse_bitwise_xor_tail(
    lexer: &mut Lexer,
    context: &mut CompileContext,
    mut left: Val,
    mut token: Token,
) -> Result<(Val, Token), String> {
    while token_is_punct(&token, "^") {
        let (right, next_token) = parse_bitwise_and_expr(lexer, context)?;
        left = emit_binary_op(context, Opcode::BwXor, left, right);
        token = next_token;
    }

    Ok((left, token))
}

/// Parse bitwise AND expression (&)
fn parse_bitwise_and_expr(
    lexer: &mut Lexer,
    context: &mut CompileContext,
) -> Result<(Val, Token), String> {
    let (left, token) = parse_logical_not_expr(lexer, context)?;
    parse_bitwise_and_tail(lexer, context, left, token)
}

fn parse_bitwise_and_expr_with_initial(
    lexer: &mut Lexer,
    context: &mut CompileContext,
    initial: Token,
) -> Result<(Val, Token), String> {
    let (left, token) = parse_logical_not_expr_with_initial(lexer, context, initial)?;
    parse_bitwise_and_tail(lexer, context, left, token)
}

fn parse_bitwise_and_tail(
    lexer: &mut Lexer,
    context: &mut CompileContext,
    mut left: Val,
    mut token: Token,
) -> Result<(Val, Token), String> {
    while token.token_type == TokenType::T_AMPERSAND_FOLLOWED_BY_VAR_OR_VARARG {
        let (right, next_token) = parse_logical_not_expr(lexer, context)?;
        left = emit_binary_op(context, Opcode::BwAnd, left, right);
        token = next_token;
    }

    Ok((left, token))
}

/// Parse logical NOT expression (!)
fn parse_logical_not_expr(
    lexer: &mut Lexer,
    context: &mut CompileContext,
) -> Result<(Val, Token), String> {
    let token = lexer.next_token()?;
    parse_logical_not_expr_with_initial(lexer, context, token)
}

fn parse_logical_not_expr_with_initial(
    lexer: &mut Lexer,
    context: &mut CompileContext,
    token: Token,
) -> Result<(Val, Token), String> {
    if token.token_type == TokenType::T_BOOLEAN_NOT {
        let (expr, next_token) = parse_logical_not_expr(lexer, context)?;
        let zero = facade::zero_val();
        let result = emit_logical_op(context, Opcode::BoolNot, expr, zero);
        return Ok((result, next_token));
    }

    // Bitwise NOT (~)
    if token_is_punct(&token, "~") {
        let (expr, next_token) = parse_logical_not_expr(lexer, context)?;
        let zero = facade::zero_val();
        let result = emit_binary_op(context, Opcode::BwNot, expr, zero);
        return Ok((result, next_token));
    }

    // Not a logical NOT — parse comparison with pre-consumed token
    parse_comparison_expr_with_token(lexer, context, Some(token))
}

/// Parse shift expression (<<, >>) — binds tighter than comparison, looser than additive
pub(crate) fn parse_shift_expr(
    lexer: &mut Lexer,
    context: &mut CompileContext,
) -> Result<(Val, Token), String> {
    let (left, token) = parse_additive_expr(lexer, context)?;
    shift_loop(lexer, context, left, token)
}

pub(crate) fn parse_shift_expr_with_initial(
    lexer: &mut Lexer,
    context: &mut CompileContext,
    initial: Token,
) -> Result<(Val, Token), String> {
    let (left, token) = parse_additive_expr_with_initial(lexer, context, initial)?;
    shift_loop(lexer, context, left, token)
}

fn shift_loop(
    lexer: &mut Lexer,
    context: &mut CompileContext,
    mut left: Val,
    mut token: Token,
) -> Result<(Val, Token), String> {
    loop {
        let opcode = match token.token_type {
            TokenType::T_SL => Opcode::Sl,
            TokenType::T_SR => Opcode::Sr,
            _ => break,
        };
        let (right, next_token) = parse_additive_expr(lexer, context)?;
        left = emit_binary_op(context, opcode, left, right);
        token = next_token;
    }

    Ok((left, token))
}

/// Parse comparison expression with optional pre-consumed token
pub(crate) fn parse_comparison_expr_with_token(
    lexer: &mut Lexer,
    context: &mut CompileContext,
    initial_token: Option<Token>,
) -> Result<(Val, Token), String> {
    let (mut left, mut token) = if let Some(tok) = initial_token {
        parse_shift_expr_with_initial(lexer, context, tok)?
    } else {
        parse_shift_expr(lexer, context)?
    };

    loop {
        // Check for comparison operators
        let is_lt = token_is_punct(&token, "<");
        let is_gt = token_is_punct(&token, ">");
        let is_cmp = matches!(
            token.token_type,
            TokenType::T_IS_EQUAL
                | TokenType::T_IS_NOT_EQUAL
                | TokenType::T_IS_SMALLER_OR_EQUAL
                | TokenType::T_IS_GREATER_OR_EQUAL
                | TokenType::T_IS_IDENTICAL
                | TokenType::T_IS_NOT_IDENTICAL
                | TokenType::T_SPACESHIP
                | TokenType::T_INSTANCEOF
        ) || is_lt
            || is_gt;
        if !is_cmp {
            break;
        }

        let (right, next_token) = parse_shift_expr(lexer, context)?;
        let (opcode, swap) = if is_lt {
            (Opcode::IsSmaller, false)
        } else if is_gt {
            (Opcode::IsSmaller, true) // swap operands
        } else {
            match token.token_type {
                TokenType::T_IS_EQUAL => (Opcode::IsEqual, false),
                TokenType::T_IS_NOT_EQUAL => (Opcode::IsNotEqual, false),
                TokenType::T_IS_SMALLER_OR_EQUAL => (Opcode::IsSmallerOrEqual, false),
                TokenType::T_IS_GREATER_OR_EQUAL => (Opcode::IsSmallerOrEqual, true),
                TokenType::T_IS_IDENTICAL => (Opcode::IsIdentical, false),
                TokenType::T_IS_NOT_IDENTICAL => (Opcode::IsNotIdentical, false),
                TokenType::T_SPACESHIP => (Opcode::Spaceship, false),
                // instanceof: the RHS parses through the shift level — a bare
                // class name compiles as a constant fetch (resolves to its own
                // name as a string at runtime), a `$var`/object RHS carries
                // the class name directly. Non-associative in PHP; chained
                // uses here evaluate left-to-right instead of erroring.
                TokenType::T_INSTANCEOF => (Opcode::InstanceOf, false),
                _ => unreachable!(),
            }
        };
        let (l, r) = if swap { (right, left) } else { (left, right) };
        left = emit_binary_op(context, opcode, l, r);
        token = next_token;
    }

    Ok((left, token))
}

/// Parse additive expression with a pre-consumed initial token
pub fn parse_additive_expr_with_initial(
    lexer: &mut Lexer,
    context: &mut CompileContext,
    initial_token: Token,
) -> Result<(Val, Token), String> {
    let (left, token) = parse_multiplicative_expr_with_initial(lexer, context, initial_token)?;
    additive_loop(lexer, context, left, token)
}

/// Parse additive expression (+, -, .)
fn parse_additive_expr(
    lexer: &mut Lexer,
    context: &mut CompileContext,
) -> Result<(Val, Token), String> {
    let (left, token) = parse_multiplicative_expr(lexer, context)?;
    additive_loop(lexer, context, left, token)
}

/// Parse multiplicative expression with a pre-consumed initial token
fn parse_multiplicative_expr_with_initial(
    lexer: &mut Lexer,
    context: &mut CompileContext,
    initial_token: Token,
) -> Result<(Val, Token), String> {
    // Unary minus / plus on the operand
    if initial_token.token_type == TokenType::T_MINUS
        || initial_token.token_type == TokenType::T_PLUS
    {
        let is_neg = initial_token.token_type == TokenType::T_MINUS;
        let next = lexer.next_token()?;
        let (operand, token) = parse_multiplicative_expr_with_initial(lexer, context, next)?;
        let result = if is_neg {
            emit_binary_op(context, Opcode::Sub, facade::zero_val(), operand)
        } else {
            operand
        };
        return multiplicative_loop(lexer, context, result, token);
    }

    // Bitwise NOT (~) in operand position
    if token_is_punct(&initial_token, "~") {
        let next = lexer.next_token()?;
        let (operand, token) = parse_multiplicative_expr_with_initial(lexer, context, next)?;
        let result = emit_binary_op(context, Opcode::BwNot, operand, facade::zero_val());
        return multiplicative_loop(lexer, context, result, token);
    }

    // Handle interpolated strings
    if initial_token.token_type == TokenType::T_CONSTANT_ENCAPSED_STRING
        && let Some(ref val) = initial_token.value
    {
        let s = val.as_str();
        if s.contains('$') {
            let result = compile_interpolated_string(s, context)?;
            let next = lexer.next_token()?;
            return multiplicative_loop(lexer, context, result, next);
        }
    }

    // Handle T_NEW
    if initial_token.token_type == TokenType::T_NEW {
        let (result, next) = compile_new_obj(lexer, context)?;
        return multiplicative_loop(lexer, context, result, next);
    }

    // Handle T_CLONE
    if initial_token.token_type == TokenType::T_CLONE {
        let (result, next) = compile_clone_obj(lexer, context)?;
        return multiplicative_loop(lexer, context, result, next);
    }

    if initial_token.token_type == TokenType::T_MATCH {
        let (result, next) = parse_match_expression(lexer, context)?;
        return multiplicative_loop(lexer, context, result, next);
    }

    if initial_token.token_type == TokenType::T_YIELD {
        let (result, next) = super::parse_expression(lexer, context)?;
        return multiplicative_loop(lexer, context, result, next);
    }

    // Handle T_FUNCTION (closure in expression position)
    if initial_token.token_type == TokenType::T_FUNCTION {
        let (result, next) = crate::engine::compile::function::compile_closure(lexer, context)?;
        return multiplicative_loop(lexer, context, result, next);
    }

    // Handle T_FN (arrow function in expression position)
    if initial_token.token_type == TokenType::T_FN {
        let (result, next) = crate::engine::compile::function::compile_arrow_fn(lexer, context)?;
        return multiplicative_loop(lexer, context, result, next);
    }

    // Handle T_STATIC
    if initial_token.token_type == TokenType::T_STATIC {
        let static_val = crate::engine::facade::string_val("static");
        let next = lexer.next_token()?;
        let (result, next_token) = parse_access_chain(lexer, context, static_val, next)?;
        return multiplicative_loop(lexer, context, result, next_token);
    }

    if initial_token.token_type == TokenType::T_ARRAY {
        let result = parse_long_array_literal(lexer, context)?;
        let next = lexer.next_token()?;
        return multiplicative_loop(lexer, context, result, next);
    }

    // Convert token to primary Val
    let initial_zval = token_to_primary(&initial_token, context)?;

    // Handle special cases based on token type
    let (left, token) = if initial_token.token_type == TokenType::T_STRING {
        let val = initial_token
            .value
            .as_ref()
            .map(|s| s.as_str())
            .unwrap_or("");
        if val == "(" {
            let (inner, close_token) = super::parse_expression(lexer, context)?;
            if token_is_punct(&close_token, ")") {
                let next = lexer.next_token()?;
                parse_access_chain(lexer, context, inner, next)?
            } else {
                return Err("Expected ')' after parenthesized expression".to_string());
            }
        } else if val == "[" {
            let result = parse_array_literal(lexer, context)?;
            let next = lexer.next_token()?;
            parse_access_chain(lexer, context, result, next)?
        } else {
            let next = lexer.next_token()?;
            if token_is_punct(&next, "(") {
                let fname = initial_token.value.as_ref().unwrap().as_str();
                let (call_result, call_next) = parse_function_call(lexer, context, fname)?;
                parse_access_chain(lexer, context, call_result, call_next)?
            } else if next.token_type == TokenType::T_PAAMAYIM_NEKUDOTAYIM {
                let class_val = crate::engine::facade::string_val(val);
                let (result, next_token) = parse_access_chain(lexer, context, class_val, next)?;
                return multiplicative_loop(lexer, context, result, next_token);
            } else {
                (initial_zval, next)
            }
        }
    } else if initial_token.token_type == TokenType::T_VARIABLE {
        let next = lexer.next_token()?;
        parse_access_chain(lexer, context, initial_zval, next)?
    } else {
        (initial_zval, lexer.next_token()?)
    };

    multiplicative_loop(lexer, context, left, token)
}

/// Parse multiplicative expression (*, /, %)
pub(crate) fn parse_multiplicative_expr(
    lexer: &mut Lexer,
    context: &mut CompileContext,
) -> Result<(Val, Token), String> {
    let (left, token) = super::primary::parse_primary_expr(lexer, context)?;
    multiplicative_loop(lexer, context, left, token)
}
