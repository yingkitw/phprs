//! OOP statement compilation (class definitions)

use crate::engine::compile::const_eval::eval_class_default_expr;
use crate::engine::compile::context::CompileContext;
use crate::engine::compile::expression::helpers::token_is_punct;
use crate::engine::compile::expression::parse_expression;
use crate::engine::compile::function::parse_params;
use crate::engine::facade::null_val;
use crate::engine::lexer::{Lexer, Token, TokenType};
use crate::engine::types::{ClassEntry, ClassMethod, Visibility};

use super::{parse_statement, skip_attribute_block};

/// Parse a class/trait body: visibility, static, readonly, final, methods, properties, use TraitName
pub(crate) fn parse_class_body(
    lexer: &mut Lexer,
    context: &mut CompileContext,
    ce: &mut ClassEntry,
) -> Result<(), String> {
    let mut next = lexer.next_token()?;
    loop {
        if token_is_punct(&next, "}") {
            break;
        }
        if next.token_type == TokenType::T_EOF {
            return Err("Unexpected EOF in class/trait body".to_string());
        }

        // Skip attributes (#[...]) before class members
        if next.token_type == TokenType::T_ATTRIBUTE {
            next = skip_attribute_block(lexer)?;
            continue;
        }

        // Handle `use TraitName;` inside class body
        if next.token_type == TokenType::T_USE {
            next = compile_use_trait(lexer, context, ce)?;
            continue;
        }

        // Parse optional `final` (PHP 8.1 final class constants) before visibility
        let mut is_final_const = if next.token_type == TokenType::T_FINAL {
            next = lexer.next_token()?;
            true
        } else {
            false
        };

        // Parse visibility modifier
        let visibility = match next.token_type {
            TokenType::T_PUBLIC => {
                next = lexer.next_token()?;
                Visibility::Public
            }
            TokenType::T_PROTECTED => {
                next = lexer.next_token()?;
                Visibility::Protected
            }
            TokenType::T_PRIVATE => {
                next = lexer.next_token()?;
                Visibility::Private
            }
            _ => Visibility::Public,
        };

        // `final` may also appear after visibility: `public final const X`
        if !is_final_const && next.token_type == TokenType::T_FINAL {
            next = lexer.next_token()?;
            is_final_const = true;
        }

        // Check for readonly (PHP 8.1)
        let is_readonly = if next.token_type == TokenType::T_READONLY {
            next = lexer.next_token()?;
            true
        } else {
            false
        };

        // Check for static
        let is_static = if next.token_type == TokenType::T_STATIC {
            next = lexer.next_token()?;
            true
        } else {
            false
        };

        // Check for const
        if next.token_type == TokenType::T_CONST {
            next = compile_class_const(lexer, context, ce, visibility, is_final_const)?;
            continue;
        }

        // Skip an optional property type hint (`int $x`, `?Foo $x`,
        // `int|string $x`). Without this the type token fell into the generic
        // skip branch and the modifiers parsed above (readonly, static,
        // visibility) were silently lost. Nothing else valid in a class body
        // begins with these tokens, so greedy consumption is safe.
        while next.token_type == TokenType::T_STRING
            || next.token_type == TokenType::T_ARRAY
            || next.token_type == TokenType::T_CALLABLE
            || token_is_punct(&next, "?")
            || token_is_punct(&next, "|")
            || token_is_punct(&next, "&")
        {
            next = lexer.next_token()?;
        }

        if next.token_type == TokenType::T_FUNCTION {
            next = compile_class_method(lexer, context, ce, visibility, is_static)?;
        } else if next.token_type == TokenType::T_VARIABLE {
            next = compile_class_property(
                lexer,
                context,
                ce,
                &next,
                is_static,
                is_readonly,
                visibility,
            )?;
        } else {
            next = lexer.next_token()?;
        }
    }
    Ok(())
}

/// Compile `use TraitName;` inside a class body — copies trait methods into the class
fn compile_use_trait(
    lexer: &mut Lexer,
    context: &CompileContext,
    ce: &mut ClassEntry,
) -> Result<Token, String> {
    let trait_name_token = lexer.next_token()?;
    let trait_name = trait_name_token
        .value
        .as_ref()
        .ok_or("Expected trait name after 'use'")?
        .as_str()
        .to_string();

    let resolved_trait = context.resolve_class_name(&trait_name);

    // Look up the trait in the class table (stored with __trait_ prefix)
    let trait_key = format!("__trait_{}", resolved_trait);
    if let Some(trait_ce) = context.class_table.get(&trait_key) {
        // Copy trait methods into the class
        for (method_name, method) in &trait_ce.methods {
            if !ce.methods.contains_key(method_name) {
                // Clone the method's op array
                let mut new_ops = Vec::new();
                for op in &method.op_array.ops {
                    new_ops.push(crate::engine::vm::Op::new(
                        op.opcode,
                        crate::engine::vm::execute_data::clone_val(&op.op1),
                        crate::engine::vm::execute_data::clone_val(&op.op2),
                        crate::engine::vm::execute_data::clone_val(&op.result),
                        op.extended_value,
                    ));
                }
                let method_file = method
                    .op_array
                    .filename
                    .clone()
                    .filter(|f| !f.is_empty())
                    .unwrap_or_else(|| format!("{}::{}", ce.name, method_name));
                let mut new_op_array =
                    crate::engine::vm::OpArray::with_capacity(new_ops.len(), method_file);
                new_op_array.ops = new_ops;
                ce.methods.insert(
                    method_name.clone(),
                    ClassMethod {
                        name: method.name.clone(),
                        visibility: method.visibility,
                        is_static: method.is_static,
                        params: method.params.clone(),
                        op_array: new_op_array,
                    },
                );
            }
        }
        // Copy trait properties
        for (prop_name, prop_val) in &trait_ce.default_properties {
            if !ce.default_properties.contains_key(prop_name) {
                ce.default_properties.insert(
                    prop_name.clone(),
                    crate::engine::vm::execute_data::clone_val(prop_val),
                );
            }
        }
    }

    let next = lexer.next_token()?;
    if token_is_punct(&next, ";") {
        Ok(lexer.next_token()?)
    } else {
        Ok(next)
    }
}

/// Compile a class definition: class Foo { public $x = 0; public function bar() { ... } }
pub(crate) fn compile_class(
    lexer: &mut Lexer,
    context: &mut CompileContext,
) -> Result<Token, String> {
    let name_token = lexer.next_token()?;
    let class_name = name_token
        .value
        .as_ref()
        .ok_or("Expected class name")?
        .as_str()
        .to_string();
    let resolved_name = context.resolve_class_name(&class_name);
    let mut ce = ClassEntry::new(&resolved_name);

    // Optional: extends ParentClass
    let mut next = lexer.next_token()?;
    if next.token_type == TokenType::T_EXTENDS {
        let parent_token = lexer.next_token()?;
        let parent_name = parent_token
            .value
            .as_ref()
            .ok_or("Expected parent class name")?
            .as_str();
        ce.parent_name = Some(context.resolve_class_name(parent_name));
        next = lexer.next_token()?;
    }

    // Optional: implements Interface1, Interface2
    //
    // The lexer emits punctuation as `T_STRING`, so an interface name cannot be
    // told apart from `{` or `,` by token type alone — the *value* has to be
    // inspected. The previous implementation looped while the token type was
    // `T_STRING`, which swallowed the class body and then failed with
    // "Expected '{' after class declaration".
    if next.token_type == TokenType::T_IMPLEMENTS {
        next = lexer.next_token()?;
        loop {
            if next.token_type == TokenType::T_EOF {
                return Err("Unexpected EOF in implements list".to_string());
            }
            // A namespace-qualified name arrives as `Name`, `\` , `Name`; the
            // lexer reports the separator separately, so join the pieces.
            if next.token_type == TokenType::T_NS_SEPARATOR {
                next = lexer.next_token()?;
                continue;
            }
            let raw = next
                .value
                .as_ref()
                .ok_or("Expected interface name after 'implements'")?
                .as_str();
            // Stop at the class body — `{` is punctuation, not a name.
            if raw == "{" {
                break;
            }
            if raw == "," {
                next = lexer.next_token()?;
                continue;
            }
            let resolved = context.resolve_class_name(raw);
            ce.interfaces
                .push(crate::engine::vm::class_hierarchy::interface_key(&resolved));
            next = lexer.next_token()?;
            if ce.interfaces.len() > crate::engine::vm::class_hierarchy::MAX_EXTENDED_INTERFACES {
                return Err("Too many implemented interfaces".to_string());
            }
        }
    }

    if !token_is_punct(&next, "{") {
        return Err("Expected '{' after class declaration".to_string());
    }

    parse_class_body(lexer, context, &mut ce)?;
    check_final_const_override(context, &ce)?;
    check_interface_contract(context, &ce)?;
    context.register_class(ce);
    lexer.next_token()
}

/// Verify the class implements every method its interfaces declare.
///
/// PHP raises a fatal error when a class does not implement an interface's
/// method, so this is a compile-time error here too. The check is skipped
/// when the interface is not yet known (an interface declared *after* the
/// implementing class is not an error in PHP either, since the check happens
/// at link time).
fn check_interface_contract(context: &CompileContext, ce: &ClassEntry) -> Result<(), String> {
    for iface_key in &ce.interfaces {
        // An interface that is not yet known is not an error here — PHP checks
        // the contract at link time, so a forward reference is fine.
        if !context.class_table.contains_key(iface_key) {
            continue;
        }
        let required = crate::engine::vm::class_hierarchy::interface_required_method_entries(
            &context.class_table,
            iface_key,
        );
        for (method_name, iface_method) in required {
            // The class itself, or any ancestor, may satisfy the contract.
            let Some(impl_method) = find_method_in_hierarchy(context, ce, method_name) else {
                let iface_name =
                    crate::engine::vm::class_hierarchy::interface_display_name(iface_key);
                return Err(format!(
                    "Class {} contains 1 abstract method and must therefore be declared abstract or implement the remaining methods ({}::{})",
                    ce.name, iface_name, method_name
                ));
            };
            check_signature_compatibility(&ce.name, iface_key, method_name, iface_method, impl_method)?;
        }
    }
    Ok(())
}

/// Enforce PHP's interface signature-compatibility rules (fatal errors in Zend):
/// the implementing method must be public, match the interface method's
/// staticness, and accept a compatible number of arguments. Constructors are
/// exempt (PHP 8 LSP exemption). Type compatibility is not checked — phprs
/// parses but does not retain parameter type declarations.
fn check_signature_compatibility(
    class_name: &str,
    iface_key: &str,
    method_name: &str,
    iface_method: &crate::engine::types::ClassMethod,
    impl_method: &crate::engine::types::ClassMethod,
) -> Result<(), String> {
    if method_name == "__construct" {
        return Ok(());
    }
    let iface_name = crate::engine::vm::class_hierarchy::interface_display_name(iface_key);

    if impl_method.visibility != crate::engine::types::Visibility::Public {
        return Err(format!(
            "Access level to {}::{}() must be public (as in class {})",
            class_name, method_name, iface_name
        ));
    }

    if impl_method.is_static && !iface_method.is_static {
        return Err(format!(
            "Cannot make non static method {}::{}() static in class {}",
            iface_name, method_name, class_name
        ));
    }
    if !impl_method.is_static && iface_method.is_static {
        return Err(format!(
            "Cannot make static method {}::{}() non static in class {}",
            iface_name, method_name, class_name
        ));
    }

    let impl_variadic = impl_method.op_array.variadic_param.is_some();
    let iface_variadic = iface_method.op_array.variadic_param.is_some();
    let impl_required = crate::engine::vm::class_hierarchy::required_param_count(impl_method);
    let iface_required = crate::engine::vm::class_hierarchy::required_param_count(iface_method);
    let incompatible = impl_required > iface_required
        || (iface_variadic && !impl_variadic)
        || (!impl_variadic && impl_method.params.len() < iface_method.params.len());
    if incompatible {
        return Err(format!(
            "Declaration of {}::{}() must be compatible with {}::{}()",
            class_name, method_name, iface_name, method_name
        ));
    }
    Ok(())
}

/// Find the method the class will dispatch to for a contract method: the
/// class's own declaration first, then the ancestor chain.
fn find_method_in_hierarchy<'a>(
    context: &'a CompileContext,
    ce: &'a ClassEntry,
    method_name: &str,
) -> Option<&'a crate::engine::types::ClassMethod> {
    if let Some(m) = ce.methods.get(method_name) {
        return Some(m);
    }
    let mut current = ce.parent_name.clone();
    let mut hops = 0;
    while let Some(name) = current {
        if hops > 64 {
            return None;
        }
        hops += 1;
        let ancestor = context.class_table.get(&name)?;
        if let Some(m) = ancestor.methods.get(method_name) {
            return Some(m);
        }
        current = ancestor.parent_name.clone();
    }
    None
}

/// Whether the class or any of its ancestors declares the method.
///
/// The class being checked is not yet in the class table (it is registered
/// after the check runs), so its own methods are consulted first via `ce`.
/// Enforce PHP 8.1 final class constants: a child class may not redeclare a
/// constant that any ancestor declared `final`. Walks the parent chain in the
/// compile-time class table (parents must be defined before children, as in Zend).
fn check_final_const_override(context: &CompileContext, ce: &ClassEntry) -> Result<(), String> {
    let Some(parent_name) = &ce.parent_name else {
        return Ok(());
    };
    if ce.constants.is_empty() {
        return Ok(());
    }
    let mut current = Some(parent_name.clone());
    let mut hops = 0;
    while let Some(cur) = current {
        if hops > 64 {
            break;
        }
        if let Some(parent_ce) = context.class_table.get(&cur) {
            for const_name in ce.constants.keys() {
                if parent_ce.final_constants.contains(const_name)
                    && parent_ce.constants.contains_key(const_name)
                {
                    return Err(format!(
                        "Cannot override final constant {}::{} in class {}",
                        parent_ce.name, const_name, ce.name
                    ));
                }
            }
            current = parent_ce.parent_name.clone();
        } else {
            break;
        }
        hops += 1;
    }
    Ok(())
}

/// Compile a trait definition: trait Foo { public function bar() { ... } }
pub(crate) fn compile_trait(
    lexer: &mut Lexer,
    context: &mut CompileContext,
) -> Result<Token, String> {
    let name_token = lexer.next_token()?;
    let trait_name = name_token
        .value
        .as_ref()
        .ok_or("Expected trait name")?
        .as_str()
        .to_string();
    let resolved_name = context.resolve_class_name(&trait_name);
    let mut ce = ClassEntry::new(&resolved_name);

    let next = lexer.next_token()?;
    if !token_is_punct(&next, "{") {
        return Err("Expected '{' after trait name".to_string());
    }

    parse_class_body(lexer, context, &mut ce)?;

    // Store trait with __trait_ prefix so it doesn't collide with classes
    let trait_key = format!("__trait_{}", resolved_name);
    ce.name = trait_key.clone();
    context.register_class(ce);
    lexer.next_token()
}

/// Compile an interface definition: `interface Foo { public function bar(); }`
///
/// An interface declares a *contract*. Its methods normally have no body —
/// `public function bar();` — but a body is allowed and provides a default
/// implementation that the implementing class may inherit.
///
/// The interface is stored in the class table under the `__interface_` prefix
/// (mirroring the `__trait_` prefix) so it never collides with a class of the
/// same name.
pub(crate) fn compile_interface(
    lexer: &mut Lexer,
    context: &mut CompileContext,
) -> Result<Token, String> {
    let name_token = lexer.next_token()?;
    let interface_name = name_token
        .value
        .as_ref()
        .ok_or("Expected interface name")?
        .as_str()
        .to_string();
    let resolved_name = context.resolve_class_name(&interface_name);
    let mut ce = ClassEntry::new(&resolved_name);

    // Optional: `interface Foo extends Bar, Baz` — an interface may extend
    // other interfaces and inherits their contract.
    let mut next = lexer.next_token()?;
    if next.token_type == TokenType::T_EXTENDS {
        next = lexer.next_token()?;
        loop {
            if next.token_type == TokenType::T_EOF {
                return Err("Unexpected EOF in interface extends list".to_string());
            }
            if next.token_type == TokenType::T_NS_SEPARATOR {
                next = lexer.next_token()?;
                continue;
            }
            let raw = next
                .value
                .as_ref()
                .ok_or("Expected interface name after 'extends'")?
                .as_str();
            if raw == "{" {
                break;
            }
            if raw == "," {
                next = lexer.next_token()?;
                continue;
            }
            let resolved = context.resolve_class_name(raw);
            ce.interfaces
                .push(crate::engine::vm::class_hierarchy::interface_key(&resolved));
            next = lexer.next_token()?;
            if ce.interfaces.len() > crate::engine::vm::class_hierarchy::MAX_EXTENDED_INTERFACES {
                return Err("Too many extended interfaces".to_string());
            }
        }
    }

    if !token_is_punct(&next, "{") {
        return Err("Expected '{' after interface name".to_string());
    }

    parse_interface_body(lexer, context, &mut ce)?;

    let iface_key = crate::engine::vm::class_hierarchy::interface_key(&resolved_name);
    ce.name = iface_key.clone();
    context.register_class(ce);
    lexer.next_token()
}

/// Parse an interface body.
///
/// Unlike a class body, an interface member may be a bodyless method
/// declaration (`public function foo();`). Such a method contributes only its
/// *name* to the contract — there is no body to execute — so it is recorded
/// with an empty op array.
fn parse_interface_body(
    lexer: &mut Lexer,
    context: &mut CompileContext,
    ce: &mut ClassEntry,
) -> Result<(), String> {
    let mut next = lexer.next_token()?;
    loop {
        if token_is_punct(&next, "}") {
            return Ok(());
        }
        if next.token_type == TokenType::T_EOF {
            return Err("Unexpected EOF in interface body".to_string());
        }

        if next.token_type == TokenType::T_ATTRIBUTE {
            next = skip_attribute_block(lexer)?;
            continue;
        }

        // Visibility modifier (interfaces default to public).
        let visibility = match next.token_type {
            TokenType::T_PUBLIC => {
                next = lexer.next_token()?;
                Visibility::Public
            }
            TokenType::T_PROTECTED => {
                next = lexer.next_token()?;
                Visibility::Protected
            }
            TokenType::T_PRIVATE => {
                next = lexer.next_token()?;
                Visibility::Private
            }
            _ => Visibility::Public,
        };

        let is_static = if next.token_type == TokenType::T_STATIC {
            next = lexer.next_token()?;
            true
        } else {
            false
        };

        if next.token_type != TokenType::T_FUNCTION {
            // Constants are allowed in interfaces; anything else is skipped.
            if next.token_type == TokenType::T_CONST {
                next = compile_class_const(lexer, context, ce, visibility, false)?;
                continue;
            }
            next = lexer.next_token()?;
            continue;
        }

        // Method declaration.
        let method_name_token = lexer.next_token()?;
        let method_name = method_name_token
            .value
            .as_ref()
            .ok_or("Expected method name")?
            .as_str()
            .to_string();

        let open_paren = lexer.next_token()?;
        if !token_is_punct(&open_paren, "(") {
            return Err("Expected '(' after method name".to_string());
        }
        let (param_names, variadic, ref_flags, param_defaults, promoted) =
            parse_params(lexer, context)?;
        if promoted.iter().any(|p| p.is_some()) {
            return Err("Cannot declare promoted property in an interface method".to_string());
        }
        let params: Vec<String> = param_names
            .iter()
            .map(|p| p.strip_prefix('$').unwrap_or(p).to_string())
            .collect();

        // Skip an optional return type before the `;` / `{`.
        let after_params = crate::engine::compile::function::skip_return_type(lexer)?;
        if token_is_punct(&after_params, ";") {
            let mut method = ClassMethod {
                name: method_name.clone(),
                visibility,
                is_static,
                params,
                op_array: crate::engine::vm::OpArray::new(String::new()),
            };
            method.op_array.variadic_param = variadic;
            method.op_array.ref_params = ref_flags;
            method.op_array.param_defaults = param_defaults;
            ce.methods.insert(method_name, method);
            next = lexer.next_token()?;
            continue;
        }

        if !token_is_punct(&after_params, "{") {
            return Err("Expected '{' or ';' after method parameters".to_string());
        }

        // Default implementation — compile the body like a class method.
        let mut method_context = CompileContext::new();
        if let Some(ref f) = context.filename {
            method_context.set_filename(f);
        }
        let mut body_token = lexer.next_token()?;
        let mut brace_depth = 1;
        while brace_depth > 0 {
            if token_is_punct(&body_token, "{") {
                brace_depth += 1;
            }
            if token_is_punct(&body_token, "}") {
                brace_depth -= 1;
                if brace_depth == 0 {
                    break;
                }
            }
            if body_token.token_type == TokenType::T_EOF {
                return Err("Unexpected EOF in method body".to_string());
            }
            body_token = parse_statement(lexer, &mut method_context, body_token)?;
        }

        let mut method = ClassMethod {
            name: method_name.clone(),
            visibility,
            is_static,
            params,
            op_array: method_context.take_op_array(),
        };
        // Same closure-table merge as compile_class_method.
        context.function_table.merge(method_context.function_table);
        method.op_array.variadic_param = variadic;
        method.op_array.ref_params = ref_flags;
        method.op_array.param_defaults = param_defaults;
        ce.methods.insert(method_name, method);
        next = lexer.next_token()?;
    }
}

/// Compile an enum definition: enum Status { case Pending; case Active; }
/// Also supports backed enums: enum Color: string { case Red = 'red'; }
pub(crate) fn compile_enum(
    lexer: &mut Lexer,
    context: &mut CompileContext,
) -> Result<Token, String> {
    let name_token = lexer.next_token()?;
    let enum_name = name_token
        .value
        .as_ref()
        .ok_or("Expected enum name")?
        .as_str()
        .to_string();
    let resolved_name = context.resolve_class_name(&enum_name);
    let mut ce = ClassEntry::new(&resolved_name);
    ce.is_enum = true;

    // Optional: backed enum type (: string or : int)
    let mut next = lexer.next_token()?;
    if token_is_punct(&next, ":") {
        let type_token = lexer.next_token()?;
        if type_token.token_type == TokenType::T_STRING {
            let type_str = type_token.value.as_ref().unwrap().as_str();
            ce.enum_base_type = match type_str {
                "string" => Some(crate::engine::types::PhpType::String),
                "int" => Some(crate::engine::types::PhpType::Long),
                _ => None,
            };
        }
        next = lexer.next_token()?;
    }

    if !token_is_punct(&next, "{") {
        return Err("Expected '{' after enum declaration".to_string());
    }

    // Parse enum body
    let mut body_token = lexer.next_token()?;
    while !token_is_punct(&body_token, "}") {
        if body_token.token_type == TokenType::T_EOF {
            return Err("Unexpected EOF in enum body".to_string());
        }

        if body_token.token_type == TokenType::T_CASE {
            let case_name_token = lexer.next_token()?;
            let case_name = case_name_token
                .value
                .as_ref()
                .ok_or("Expected case name after 'case'")?
                .as_str()
                .to_string();

            let peek = lexer.next_token()?;
            if peek.token_type == TokenType::T_EQUAL {
                let (case_value, after) = parse_expression(lexer, context)?;
                ce.constants.insert(case_name, case_value);
                body_token = after;
            } else {
                // For pure enums, store the case name as its value
                let name_val = crate::engine::facade::string_val(&case_name);
                ce.constants.insert(case_name, name_val);
                body_token = peek;
            }

            if token_is_punct(&body_token, ";") {
                body_token = lexer.next_token()?;
            }
        } else if body_token.token_type == TokenType::T_FUNCTION {
            // Enum methods (like __construct or custom methods)
            body_token = compile_class_method(lexer, context, &mut ce, Visibility::Public, false)?;
        } else {
            body_token = lexer.next_token()?;
        }
    }

    context.register_class(ce);
    lexer.next_token()
}

/// Compile a class method definition
fn compile_class_method(
    lexer: &mut Lexer,
    context: &mut CompileContext,
    ce: &mut ClassEntry,
    visibility: Visibility,
    is_static: bool,
) -> Result<Token, String> {
    let method_name_token = lexer.next_token()?;
    let method_name = method_name_token
        .value
        .as_ref()
        .ok_or("Expected method name")?
        .as_str()
        .to_string();

    // Parse parameter list: (param1, param2, ...)
    let open_paren = lexer.next_token()?;
    if !token_is_punct(&open_paren, "(") {
        return Err("Expected '(' after method name".to_string());
    }

    let (param_names, variadic, ref_flags, param_defaults, promoted) =
        parse_params(lexer, context)?;
    let params: Vec<String> = param_names
        .iter()
        .map(|p| p.strip_prefix('$').unwrap_or(p).to_string())
        .collect();

    // Constructor property promotion (PHP 8.0): a parameter with a visibility
    // modifier declares a property that is assigned from the argument when
    // the constructor runs. Only `__construct` may promote.
    let promoted_indices: Vec<usize> = promoted
        .iter()
        .enumerate()
        .filter_map(|(i, p)| p.is_some().then_some(i))
        .collect();
    if !promoted_indices.is_empty() && method_name != "__construct" {
        return Err(format!(
            "Cannot declare promoted property in {}::{}() — promotion is only allowed in __construct",
            ce.name, method_name
        ));
    }
    for i in &promoted_indices {
        let pp = promoted[*i].expect("checked Some above");
        let prop_name = &params[*i];
        let default = param_defaults[*i]
            .clone()
            .unwrap_or_else(crate::engine::facade::null_val);
        ce.default_properties.insert(prop_name.clone(), default);
        ce.property_flags.insert(
            prop_name.clone(),
            crate::engine::types::PropertyFlags {
                visibility: pp.visibility,
                is_static: false,
                is_readonly: pp.is_readonly,
                is_final: false,
            },
        );
    }

    // Skip an optional return type (`): ?type`, unions/intersections included)
    // before the body — same handling as plain functions.
    let open_brace = crate::engine::compile::function::skip_return_type(lexer)?;
    if !token_is_punct(&open_brace, "{") {
        return Err("Expected '{' after method parameters".to_string());
    }

    // Compile method body into a separate op array (inherit source file for __FILE__ / includes)
    let mut method_context = CompileContext::new();
    if let Some(ref f) = context.filename {
        method_context.set_filename(f);
    }
    // `self::` / `parent::` inside the body resolve against the defining
    // class (and its declared parent) — known at compile time.
    method_context.current_class = Some(ce.name.clone());
    method_context.parent_class = ce.parent_name.clone();
    // Promoted properties are assigned before any body statement runs:
    // emit `$this->prop = $param` ahead of the body ops.
    for i in &promoted_indices {
        let prop_name = &params[*i];
        method_context.emit_opcode(
            crate::engine::vm::Opcode::AssignObjProp,
            crate::engine::vm::var_ref("this"),
            crate::engine::facade::string_val(prop_name),
            crate::engine::vm::var_ref(prop_name),
        );
    }
    let mut body_token = lexer.next_token()?;
    let mut brace_depth = 1;
    while brace_depth > 0 {
        if token_is_punct(&body_token, "{") {
            brace_depth += 1;
        }
        if token_is_punct(&body_token, "}") {
            brace_depth -= 1;
            if brace_depth == 0 {
                break;
            }
        }
        if body_token.token_type == TokenType::T_EOF {
            return Err("Unexpected EOF in method body".to_string());
        }
        body_token = parse_statement(lexer, &mut method_context, body_token)?;
    }

    let mut method = ClassMethod {
        name: method_name.clone(),
        visibility,
        is_static,
        params,
        op_array: method_context.take_op_array(),
    };
    // Closures (and nested named functions) defined in the body were stored
    // in method_context's own function table — merge them into the enclosing
    // table so the VM can reach them at call time.
    context.function_table.merge(method_context.function_table);
    method.op_array.variadic_param = variadic;
    method.op_array.ref_params = ref_flags;
    method.op_array.param_defaults = param_defaults;
    ce.methods.insert(method_name, method);
    lexer.next_token()
}

/// Compile a class property definition
fn compile_class_property(
    lexer: &mut Lexer,
    context: &mut CompileContext,
    ce: &mut ClassEntry,
    token: &Token,
    is_static: bool,
    is_readonly: bool,
    visibility: Visibility,
) -> Result<Token, String> {
    let prop_name = token.value.as_ref().unwrap().as_str();
    let prop_name = prop_name.strip_prefix('$').unwrap_or(prop_name).to_string();

    // PHP 8.1: readonly applies only to non-static, defaultless properties
    // (promoted constructor properties are exempt from the default-value rule
    // and are registered through a different path).
    if is_readonly && is_static {
        return Err(format!(
            "Readonly property {}::$${} cannot be static",
            ce.name, prop_name
        ));
    }

    let peek = lexer.next_token()?;
    if is_readonly && peek.token_type == TokenType::T_EQUAL {
        return Err(format!(
            "Readonly property {}::$${} cannot have default value",
            ce.name, prop_name
        ));
    }

    let mut next = if peek.token_type == TokenType::T_EQUAL {
        let (default_val, after) = eval_class_default_expr(lexer, context)?;
        if is_static {
            ce.static_properties.insert(prop_name.clone(), default_val);
        } else {
            ce.default_properties.insert(prop_name.clone(), default_val);
        }
        after
    } else {
        if is_static {
            ce.static_properties.insert(prop_name.clone(), null_val());
        } else {
            ce.default_properties.insert(prop_name.clone(), null_val());
        }
        peek
    };

    ce.property_flags.insert(
        prop_name.clone(),
        crate::engine::types::PropertyFlags {
            visibility,
            is_static,
            is_readonly,
            is_final: false,
        },
    );

    // Skip semicolon
    if token_is_punct(&next, ";") {
        next = lexer.next_token()?;
    }
    Ok(next)
}

/// Compile a class constant: const NAME = value;
fn compile_class_const(
    lexer: &mut Lexer,
    context: &mut CompileContext,
    ce: &mut ClassEntry,
    _visibility: Visibility,
    is_final: bool,
) -> Result<Token, String> {
    let name_token = lexer.next_token()?;
    let const_name = name_token
        .value
        .as_ref()
        .ok_or("Expected constant name after 'const'")?
        .as_str()
        .to_string();

    let eq_token = lexer.next_token()?;
    if eq_token.token_type != TokenType::T_EQUAL {
        return Err("Expected '=' after constant name".to_string());
    }

    let (value, after) = eval_class_default_expr(lexer, context)?;
    ce.constants.insert(const_name.clone(), value);
    if is_final {
        ce.final_constants.insert(const_name);
    }

    let mut next = after;
    if token_is_punct(&next, ";") {
        next = lexer.next_token()?;
    }
    Ok(next)
}
