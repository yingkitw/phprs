<?php
/**
 * Explicit parent-scope calls: `parent::method()`, plus `self::` and
 * `static::` scope resolution (PHP's classic override-delegation pattern).
 *
 * Inside a class body the compiler resolves `self` to the defining class and
 * `parent` to its declared parent; `static` stays runtime-resolved for late
 * static binding. Closures compiled inside a method keep the class scope.
 */
class Renderer
{
    const FORMAT = 'text';

    public static function engine(): string
    {
        return 'plain';
    }

    public function render(string $body): string
    {
        return '[' . self::FORMAT . ':' . static::engine() . '] ' . $body;
    }
}

class HtmlRenderer extends Renderer
{
    const FORMAT = 'html';

    public static function engine(): string
    {
        return 'html';
    }

    public function render(string $body): string
    {
        // Delegate to the parent, then decorate.
        return '<em>' . parent::render($body) . '</em>';
    }
}

class SafeRenderer extends HtmlRenderer
{
    public function render(string $body): string
    {
        // Two hops up the chain: SafeRenderer → HtmlRenderer → Renderer.
        return strtoupper(parent::render($body));
    }
}

echo (new Renderer())->render('hello'), "\n";
echo (new HtmlRenderer())->render('hello'), "\n";
echo (new SafeRenderer())->render('hello'), "\n";
