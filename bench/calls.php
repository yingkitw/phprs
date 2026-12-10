<?php
// Function-call throughput: exercises per-call frame setup.
function add($a, $b) {
    return $a + $b;
}
$total = 0;
for ($i = 0; $i < 20000; $i++) {
    $total = add($total, $i);
}
echo $total, "\n";
