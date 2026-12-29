# See4Spec Specification & Contract Patterns

## Pattern 1: Inline Gherkin Scenario Spec on a Component
Use when defining concrete behavior directly in YAML:

```yaml
- id: gateway
  kind: component
  name: Payment Gateway Adapter
  source:
    - src/payments/gateway.rs
  uses:
    - to: payments.ledger
      label: Records settlement entry
      protocol: Internal API
  specs:
    - id: PAY-CHG-01
      title: Reject duplicate idempotency keys cleanly
      kind: functional
      status: draft
      scenarios:
        - name: Duplicate charge attempt returns cached outcome
          given:
            - A completed charge exists for key "idem_123"
          when: Client submits another charge with key "idem_123"
          then:
            - Returns cached transaction ID without charging card twice
            - Emits no duplicate entry to payments.ledger
```

## Pattern 2: Hydrating an OpenSpec Markdown File via `spec_ref`
Use when detailed requirements already live in Markdown. Leave `text`, `criteria`, and `scenarios` omitted in YAML so See4Spec hydrates them automatically:

`arch/specs/payments.md`:
```markdown
## Idempotent Refunds

#### Scenario: Partial refund updates remaining balance
- GIVEN a settled charge of $100
- WHEN a refund of $40 is requested
- THEN refunds $40 and sets remaining refundable balance to $60
- AND prevents a follow-up refund of $70 with HTTP 409
```

`arch/systems/payments.yaml`:
```yaml
specs:
  - id: PAY-REF-01
    title: Enforce refundable balance bounds on partial refunds
    kind: contract
    status: draft
    spec_ref:
      path: ../specs/payments.md#idempotent-refunds
```

## Pattern 3: Code-Embedded `@spec-def` Block
Use when specifications belong directly alongside production code inside a node's `source:` path. Remember the owning node must list the file or directory in `source:`:

```rust
/// @spec-def PRC-TAX-01: Apply regional VAT rates accurately
/// KIND: functional
/// WHEN order total and ISO country code are supplied
/// THEN computes tax rounded half-up to nearest cent
/// THEN returns zero tax for tax-exempt B2B VAT IDs
pub fn compute_tax(cents: i64, country: &str, vat_exempt: bool) -> i64 { ... }
```

*(Tree-sitter parses `///`, `//`, `/* */`, and `#` comments in `.rs`, `.ts`, `.tsx`, `.js`, `.py`, `.go`.)*

## Pattern 4: Inline OpenAPI 3.1 Edge Contract
Attach `contract:` on `uses:` or `relations:` to render an HTTP/AsyncAPI table in `<arch-viewer>`:

```yaml
uses:
  - to: payments.ledger
    label: Appends double-entry postings
    protocol: HTTP/JSON
    contract:
      path: ../contracts/ledger-api.yaml
      format: openapi
      summary: Double-entry ledger posting API
```

## Pattern 5: Cross-Cutting Concern as a Flow + Flow Spec
Use `flows:` with flow-level `specs:` for invariants spanning multiple components (auth/authz, audit trails, idempotency, retries, correlation IDs, multi-step transactions). Every `step` (`from → to`) must match a declared `uses:` or `relations:` edge (`W001`). `see4spec context` automatically hydrates flow specs onto every participating component slice so individual component blast radii stay small while cross-cutting invariants stay centrally governed:

```yaml
flows:
  - id: idempotent-checkout
    name: Idempotent Checkout & Audit Trail
    summary: Ensures retries never double-charge and every settlement emits an audit record
    steps:
      - from: shop.api.checkout
        to: shop.payments.gateway
        label: Submits charge with idempotency key
      - from: shop.payments.gateway
        to: shop.payments.ledger
        label: Appends settlement posting
    specs:
      - id: FLOW-CHK-IDEM-01
        title: Retried checkout preserves idempotency and emits one audit entry
        kind: invariant
        status: draft
        criteria:
          - Propagates the caller idempotency key and correlation ID across every step
          - Emits at most one settlement ledger entry per idempotency key
```
