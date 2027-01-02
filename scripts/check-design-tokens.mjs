import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join, relative, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

/**
 * Guards the renderer design system:
 *  - raw colours live only in styles/tokens.css
 *  - components use semantic token utilities, not Tailwind palette colours
 *  - every semantic token exists in both themes
 *  - every token referenced by the Tailwind theme layer is defined
 *
 * Add `design-tokens-allow` to a source line only for a deliberate platform
 * or third-party exception, with a nearby explanation.
 */

const scriptDirectory = fileURLToPath(new URL('.', import.meta.url));
const repoRoot = join(scriptDirectory, '..');
const rendererDirectory = join(repoRoot, 'src', 'renderer');
const tokensPath = join(rendererDirectory, 'styles', 'tokens.css');
const themePath = join(rendererDirectory, 'index.css');
const allowMarker = 'design-tokens-allow';

const paletteColors = [
  'slate',
  'gray',
  'zinc',
  'neutral',
  'stone',
  'red',
  'orange',
  'amber',
  'yellow',
  'lime',
  'green',
  'emerald',
  'teal',
  'cyan',
  'sky',
  'blue',
  'indigo',
  'violet',
  'purple',
  'fuchsia',
  'pink',
  'rose',
  'black',
  'white',
].join('|');

const utilityPrefixes = [
  'bg',
  'text',
  'border(?:-[trblxyse])?',
  'ring(?:-offset)?',
  'fill',
  'stroke',
  'from',
  'via',
  'to',
  'outline',
  'decoration',
  'divide(?:-[xy])?',
  'shadow',
  'accent',
  'caret',
].join('|');

const rawColorPatterns = [
  {
    name: 'palette colour utility',
    pattern: new RegExp(
      String.raw`(?<![\w-])(?:${utilityPrefixes})-(?:${paletteColors})(?:-\d{1,3})?(?:\/\d+)?\b`,
      'g'
    ),
  },
  {
    name: 'arbitrary colour utility',
    pattern: new RegExp(
      String.raw`(?<![\w-])(?:${utilityPrefixes})-\[(?!url\()[^\]]*(?:#[0-9a-fA-F]{3,8}|(?:rgba?|hsla?|oklch|oklab|lab|lch|hwb|color|color-mix)\(|var\(--)[^\]]*\](?:\/\d+)?`,
      'g'
    ),
  },
  {
    name: 'raw colour literal',
    pattern:
      /#[0-9a-fA-F]{3,8}\b|(?<![\w-])(?:rgba?|hsla?|oklch|oklab|lab|lch|hwb|color-mix)\(/g,
  },
  {
    name: 'inline colour value',
    pattern:
      /\b(?:color|backgroundColor|borderColor|fill|stroke)\s*:\s*(['"])(?!#|var\(|currentColor|transparent)[^'"]*\1/g,
  },
];

const cssColorPattern =
  /#[0-9a-fA-F]{3,8}\b|(?<![\w-])(?:rgba?|hsla?|oklch|oklab|lab|lch|hwb|color-mix)\(/g;

function toRepoPath(filePath) {
  return relative(repoRoot, filePath).split(sep).join('/');
}

function collectFiles(directory, extensions, files = []) {
  for (const entry of readdirSync(directory)) {
    const entryPath = join(directory, entry);
    if (statSync(entryPath).isDirectory()) {
      collectFiles(entryPath, extensions, files);
    } else if (extensions.some((extension) => entry.endsWith(extension))) {
      files.push(entryPath);
    }
  }

  return files;
}

function findLineViolations(css, line, index) {
  const issues = [];
  for (const pattern of rawColorPatterns) {
    for (const match of line.matchAll(pattern.pattern)) {
      issues.push(
        `${toRepoPath(css)}:${index + 1} ${pattern.name} "${match[0]}"`
      );
    }
  }

  return issues;
}

const issues = [];
const sourceFiles = collectFiles(rendererDirectory, ['.ts', '.tsx']);
const cssFiles = collectFiles(rendererDirectory, ['.css']);

for (const file of sourceFiles) {
  const lines = readFileSync(file, 'utf8').split(/\r?\n/);
  lines.forEach((line, index) => {
    if (line.includes(allowMarker)) {
      return;
    }

    issues.push(...new Set(findLineViolations(file, line, index)));
  });
}

for (const file of cssFiles) {
  if (file === tokensPath) {
    continue;
  }

  const lines = readFileSync(file, 'utf8').split(/\r?\n/);
  lines.forEach((line, index) => {
    if (line.includes(allowMarker)) {
      return;
    }

    for (const match of line.matchAll(cssColorPattern)) {
      issues.push(
        `${toRepoPath(file)}:${index + 1} raw colour literal "${match[0]}"`
      );
    }
  });
}

const tokensCss = readFileSync(tokensPath, 'utf8');
const themeCss = readFileSync(themePath, 'utf8');

function collectBlockVars(selectorPattern) {
  const vars = new Map();

  for (const block of tokensCss.matchAll(selectorPattern)) {
    for (const declaration of block[1].matchAll(/^\s*(--[\w-]+)\s*:/gm)) {
      vars.set(declaration[1], declaration[0].trim());
    }
  }

  return vars;
}

const rootVars = collectBlockVars(/:root\s*\{([^}]*)\}/g);
const darkVars = collectBlockVars(/\.dark\s*\{([^}]*)\}/g);
const isSharedPrimitive = (name) =>
  /^--(?:brand|neutral)-/.test(name) || name === '--radius';

const semanticRootVars = [...rootVars.keys()].filter(
  (name) => !isSharedPrimitive(name)
);

for (const name of semanticRootVars) {
  if (!darkVars.has(name)) {
    issues.push(`tokens.css .dark is missing semantic token ${name}`);
  }
}

for (const name of darkVars.keys()) {
  if (!rootVars.has(name)) {
    issues.push(`tokens.css .dark defines unknown token ${name}`);
  }
}

const themeBlock = themeCss.match(/@theme\s+inline\s*\{([\s\S]*?)\n\}/);
if (!themeBlock) {
  issues.push('index.css is missing an @theme inline block');
} else {
  const mappedVars = new Set();
  for (const reference of themeBlock[1].matchAll(/var\((--[\w-]+)\)/g)) {
    const name = reference[1];
    mappedVars.add(name);
    if (!rootVars.has(name)) {
      issues.push(`index.css @theme references undefined token ${name}`);
    }
  }

  const unmappedAllowed = new Set(['--highlight-ring', '--scrollbar-thumb']);
  for (const name of semanticRootVars) {
    if (!mappedVars.has(name) && !unmappedAllowed.has(name)) {
      issues.push(
        `index.css @theme does not expose semantic token ${name} as a utility`
      );
    }
  }
}

if (issues.length > 0) {
  console.error('Design token check failed:');
  for (const issue of issues) {
    console.error(`  - ${issue}`);
  }
  process.exit(1);
}

console.log(
  `Design token check passed (${sourceFiles.length} source files, ${semanticRootVars.length} semantic tokens).`
);
