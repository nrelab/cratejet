// Placeholder entrypoint. Implement installer + env wiring in CJ-0501..CJ-0505.
// Keep this file dependency-free until the Action bundling approach is selected.
'use strict';

const requiredInputs = ['INPUT_ENDPOINT', 'INPUT_SCCACHE-VERSION'];
for (const name of requiredInputs) {
  const normalized = name.replaceAll('-', '_');
  const value = process.env[normalized] ?? process.env[name];
  if (!value || value.trim() === '') {
    console.error(`::error::Missing required CrateJet Action input: ${name}`);
    process.exit(1);
  }
}
console.error('::error::CrateJet Action scaffold only. Binary installation and configuration are not implemented yet.');
process.exit(1);
