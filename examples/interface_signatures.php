<?php
// Interface signature compatibility (PHP fatal-error semantics):
// implementations may widen a signature (optional params, variadic) but
// never narrow it — incompatible declarations are compile-time errors.
interface Repository {
    public function find($id);
    public function search($criteria, $limit);
    public function save(...$entities);
}

class MemoryRepository implements Repository {
    // Widening: making $limit optional is compatible.
    public function search($criteria, $limit = 10) {
        return "search:$criteria/$limit";
    }
    public function find($id) {
        return "find:$id";
    }
    // Variadic implementation satisfies the variadic contract.
    public function save(...$entities) {
        return "saved:" . count($entities);
    }
}

$repo = new MemoryRepository();
echo $repo->find(7), "|";
echo $repo->search("php"), "|";
echo $repo->search("php", 3), "|";
echo $repo->save("a", "b", "c");
