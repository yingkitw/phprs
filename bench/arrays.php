<?php
// Array throughput: build a hash and look the keys up again.
// Exposes hash-table lookup cost as the table grows.
$a = [];
for ($i = 0; $i < 4000; $i++) {
    $a["key_$i"] = $i;
}
$total = 0;
for ($i = 0; $i < 4000; $i++) {
    $total += $a["key_$i"];
}
echo $total, "\n";
