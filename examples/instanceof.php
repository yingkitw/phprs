<?php
/**
 * The `instanceof` operator (PHP comparison-level type guard).
 *
 * `$subject instanceof Target` — Target may be a bare class name, a variable
 * holding a class name, another object, or the self/static/parent keywords.
 * Non-object subjects yield false (PHP semantics). The relation walks the
 * parent chain and the interface list, so implements/extends both count.
 */
interface Animal
{
    public function speak(): string;
}

class Dog implements Animal
{
    public function speak(): string
    {
        return "woof";
    }
}

class Puppy extends Dog
{
    public function speak(): string
    {
        return "yip";
    }
}

class Cat
{
    public function speak(): string
    {
        return "meow";
    }
}

/** Type-guarded dispatch — the classic instanceof use case. */
function greet(Animal $a): string
{
    if ($a instanceof Puppy) {
        return "puppy says " . $a->speak();
    }
    if ($a instanceof Dog) {
        return "dog says " . $a->speak();
    }
    return "unknown animal";
}

$dog = new Dog();
$puppy = new Puppy();
$cat = new Cat();

echo greet($dog), "\n";
echo greet($puppy), "\n";

var_dump($dog instanceof Animal);   // true: implements
var_dump($puppy instanceof Dog);    // true: extends
var_dump($dog instanceof Cat);      // false
var_dump($cat instanceof Animal);   // false
var_dump(null instanceof Dog);      // false: non-object subject

$cls = "Dog";
var_dump($dog instanceof $cls);     // true: variable class name
