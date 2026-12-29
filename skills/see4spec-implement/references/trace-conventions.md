# See4Spec `@spec` Traceability Conventions

See4Spec parses **AST comment nodes** via Tree-sitter (`rust`, `typescript`/`tsx`/`javascript`, `python`, `go`) plus regex comment fallback for other languages. Because it walks AST comments specifically, `@spec` strings inside string literals or test fixtures are safely ignored—while prose comments containing `@spec <TOKEN>` **will** be scanned as trace tags! Always place `@spec <ID>` on **test functions only** (reserve `@spec-def <ID>: <Title>` for production code definitions).

## Language Syntax Examples

### Rust
Place `// @spec <ID>` immediately above `#[test]`:
```rust
// @spec CALC-DIV-01
#[test]
fn divides_positive_numbers_and_rejects_zero() {
    assert_eq!(safe_div(10.0, 4.0).unwrap(), 2.5);
    assert_eq!(safe_div(1.0, 0.0).unwrap_err(), "division by zero");
}
```

### TypeScript / JavaScript
Place `// @spec <ID>` immediately above `it(...)` / `test(...)` or an exported function:
```ts
// @spec PAY-CHG-01
it("returns cached transaction ID on duplicate idempotency key", () => {
  // assertions...
});
```

### Python
For top-level `pytest` functions, place `# @spec <ID>` on the line above `def test_...` or on the first line inside it.
For **`unittest.TestCase` methods**, always place `# @spec <ID>` on the **first line inside `def test_...():`**—putting it above the first method inside a class body causes Tree-sitter to attribute the trace to the enclosing `Test...` class symbol instead of the test method:
```python
class TestRateLimit(unittest.TestCase):
    def test_rate_limit_includes_retry_after(self):
        # @spec AUTH-RATE-01
        assert resp.status_code == 429
        assert int(resp.headers["Retry-After"]) >= 1
```

### Go
Place `// @spec <ID>` immediately above `func Test...(t *testing.T)`:
```go
// @spec API-HEALTH-01
func TestHealthcheck(t *testing.T) {
    // assertions...
}
```

## Associating Executed Test Results (`--results`)
If your test runner emits JUnit XML or CTRF JSON (`--results report.xml`), `see4spec` matches `<testsuite>/<testcase>` names or file paths back to linked symbols, flipping `verifyState` from `linked` to `passed` or `failed`.
