# Inside the PRPL VM, by Its Tests

This book has 40 pages. A passing test made each page.

```mermaid
graph TD
    root["Inside the PRPL VM, by Its Tests"]
    root --> n_01_unit["Unit tests"]
    n_01_unit --> n_01_unit_01_lexer["Lexer"]
    n_01_unit --> n_01_unit_02_parser["Parser"]
    n_01_unit --> n_01_unit_03_values["Values"]
    n_01_unit --> n_01_unit_04_types["Static types"]
    root --> n_02_integration["Integration tests"]
    n_02_integration --> n_02_integration_01_checker["Checker"]
    n_02_integration --> n_02_integration_02_runtime["Runtime"]
    n_02_integration --> n_02_integration_03_packages["Packages"]
    n_02_integration --> n_02_integration_04_language_server["Language server"]
    root --> n_03_e2e["End-to-end tests"]
```

- [Unit tests](01-unit/index.md)
- [Integration tests](02-integration/index.md)
- [End-to-end tests](03-e2e/index.md)
