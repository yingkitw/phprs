<?php
// Arithmetic throughput: hot loop with mixed integer ops.
// Sized to stay under the VM's 1M-instruction safety cap.
$sum = 0;
for ($i = 0; $i < 50000; $i++) {
    $sum += $i * 3;
}
echo $sum, "\n";
