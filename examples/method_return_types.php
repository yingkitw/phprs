<?php
/**
 * Class-method return types (PHP 7.0+ / PHP 8 union & nullable forms).
 *
 * Return types parse on plain functions AND class methods — visibility
 * variants, static methods, nullable (?type), unions (int|string),
 * class-name, self/static/parent, and interface/trait declarations.
 */
class Greeter
{
    public function greet(): string
    {
        return "hello";
    }

    protected function secret(): int
    {
        return 42;
    }

    public function leak(): int
    {
        return $this->secret();
    }

    public static function tag(): string
    {
        return "static";
    }

    public function find(bool $hit): ?int
    {
        return $hit ? 7 : null;
    }

    public function pick(int $i): int|string
    {
        return $i === 0 ? "zero" : $i;
    }
}

interface Named
{
    public function name(): string;
}

class User implements Named
{
    public function name(): string
    {
        return "ada";
    }
}

$g = new Greeter();
echo $g->greet(), "|", $g->leak(), "|", Greeter::tag(), "|";
echo $g->find(true), "|", $g->pick(0), "|", (new User())->name(), "\n";
