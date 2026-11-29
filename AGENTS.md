# Agent instructions

## Dynabook physical hardware qualification

The owner's Toshiba Dynabook SS2000M has a dedicated hardware qualification controller: [dynabook-agentd](https://github.com/kevsthabest/dynabook-agentd), a private repository. Agents with authorized access should read its AGENTS.md before proposing or performing a physical test. Do not assume hardware access or test execution merely from a passing CI build.

Build and validate in this source repository first. Pin the successful source CI run, exact source commit, artifact ID, ZIP SHA-256, and approved file hashes; submit a reviewed fixed test adapter and manifest to the private coordinator. The controller owns the trusted LAZYDOG runner, hardware credentials, serialized execution, state interlocks, evidence collection, and recovery checks. Never attach a persistent hardware runner to a public repository or expose hardware access to untrusted PR code. Never place credentials or private connection details in source. Only report physical pass after actual collected evidence meets the test-specific criteria.

If a compatible adapter does not exist, implement and test one in the coordinator before running on hardware. Use test-specific boot profile, staging isolation, baseline, cleanup and stop conditions. No arbitrary remote commands, automatic reboot/retry after a hardlock, or force-unloading retained resources. Do not reuse a CardBus qualification adapter for unrelated applications or graphics tests.
