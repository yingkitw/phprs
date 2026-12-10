<?php
// Arrow functions (PHP 7.4+): fn($x) => expr with implicit by-value capture.
$factor = 3;
$mul = fn($x) => $x * $factor;
echo "mul: " . $mul(7) . "\n";

$nums = [1, 2, 3, 4];
$out = array_map(fn($n) => $n + 10, $nums);
echo "map: " . implode(",", $out) . "\n";

// Captures bind at creation time, not call time.
$a = 1;
$f = fn() => $a;
$a = 99;
echo "frozen: " . $f() . "\n";

// Nested arrows: currying.
$add = fn($x) => fn($y) => $x + $y;
echo "curry: " . $add(5)(3) . "\n";
