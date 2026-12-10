<?php
// Lifecycle hooks: shutdown functions, autoloaders, error + exception handlers.

// 1. Shutdown functions run at script end, in registration order.
function cleanup() { echo "cleanup\n"; }
register_shutdown_function("cleanup");
register_shutdown_function(function() { echo "closeDb\n"; });

// 2. Autoloaders fire when an unknown class is instantiated.
spl_autoload_register(function($class) { echo "autoload:" . $class . "\n"; });
try {
    $x = new NotYetDefined();
} catch (Error $e) {
    // PHP semantics: after the autoload chain fails, instantiation is a
    // catchable Error — not a silent hollow object.
    echo "not-found:" . $e->getMessage() . "\n";
}

// 3. A user error handler intercepts trigger_error diagnostics.
set_error_handler(function($errno, $errstr) { echo "caught:" . $errstr . "\n"; });
trigger_error("something went wrong");

// 4. A global exception handler catches otherwise-uncaught exceptions.
set_exception_handler(function($e) { echo "handler:" . $e->getMessage() . "\n"; });

echo "body\n";
// Note: an actual uncaught `throw` correctly makes the script fail (PHP exits
// nonzero even when the handler runs), so the live demonstration lives in
// tests/lifecycle_hooks.rs — `test_exception_handler_catches_uncaught`.
