<?php
// Variable-access throughput: symbol table reads and writes in a hot loop.
$a = 1;
$b = 2;
$c = 3;
for ($i = 0; $i < 50000; $i++) {
    $a = $b + $c;
}
echo $a, "\n";
