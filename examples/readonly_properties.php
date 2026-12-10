<?php
// Readonly properties (PHP 8.1): initialized exactly once, from a class
// scope related to the declaring class. Violations raise a catchable Error.
class User {
    public readonly string $name;
    public readonly int $created;

    public function __construct(string $name) {
        $this->name = $name;      // first write: initialization
        $this->created = 1733;    // each property initializes once
    }
}

// Constructor promotion combines with readonly.
class Point {
    public function __construct(
        public readonly int $x,
        public readonly int $y,
    ) {}
}

$u = new User("ada");
echo $u->name, "|", $u->created, "|";

$p = new Point(3, 4);
echo $p->x, ",", $p->y, "|";

// A second write is a catchable Error, as in PHP.
class Mutator {
    public readonly int $v;
    public function __construct() { $this->v = 1; }
    public function poke() { $this->v = 2; }
}
$m = new Mutator();
try {
    $m->poke();
    echo "no-throw";
} catch (Error $e) {
    echo "caught";
}
