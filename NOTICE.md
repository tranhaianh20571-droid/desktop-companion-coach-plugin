# Third-party notices

## Microsoft AI Engineering Coach

The review window's detection rules, flow score, Skill Finder fingerprinting and the
untrusted-data guard text started from Microsoft AI Engineering Coach,
<https://github.com/microsoft/AI-Engineering-Coach>, commit `e8e2eec51c8cc37ea166a48677efb49f73736a6a`.
Adapted code lives in `crates/coach-core/src/insights.rs` and `crates/coach-core/src/ai.rs`.
Rules were then reworked against the 2026 vendor guides: some were retired, some reworked, and the
severity penalties follow the upstream `SEVERITY_PENALTIES` (12/7/3). Which rules came from where,
and which thresholds are upstream defaults versus uncalibrated, is documented per rule in
`docs/scoring-standard.md`. This project is not affiliated with or endorsed by Microsoft.

```
MIT License

Copyright (c) Microsoft Corporation.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE
```
