<?php
// String throughput: repeated concatenation in a hot loop.
$s = "";
for ($i = 0; $i < 5000; $i++) {
    $s = $s . "x";
}
echo strlen($s), "\n";
