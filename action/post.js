'use strict';
// CrateJet post step: report sccache stats. Never prints credentials —
// sccache --show-stats output contains counters only.

const { execFileSync } = require('node:child_process');
const fs = require('node:fs');

function collectStats(exec = execFileSync) {
  try {
    return exec('sccache', ['--show-stats'], { encoding: 'utf8' });
  } catch (error) {
    return `sccache stats unavailable: ${error.message}`;
  }
}

function main() {
  const stats = collectStats();
  console.log(stats);
  const summaryFile = process.env.GITHUB_STEP_SUMMARY;
  if (summaryFile) {
    fs.appendFileSync(summaryFile, `## CrateJet / sccache stats\n\n\`\`\`\n${stats}\n\`\`\`\n`);
  }
}

if (require.main === module) {
  main();
}

module.exports = { collectStats };
