<?php
/**
 * Constructor property promotion (PHP 8.0).
 *
 * Visibility modifiers on __construct parameters declare properties that are
 * assigned from the arguments before the body runs. Defaults become property
 * defaults; `readonly` is accepted alongside the visibility.
 */
class Invoice
{
    public function __construct(
        public string $id,
        private float $amount = 0.0,
        protected readonly string $currency = 'USD',
    ) {
        if ($this->amount < 0) {
            $this->amount = 0.0;
        }
    }

    public function summary(): string
    {
        return sprintf('%s: %.2f %s', $this->id, $this->amount, $this->currency);
    }
}

$a = new Invoice('INV-1', 42.5);
$b = new Invoice('INV-2');

echo $a->summary(), "\n";
echo $b->summary(), "\n";
echo $a->id, " is public\n";
