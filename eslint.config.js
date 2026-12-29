import js from '@eslint/js'
import prettierConfig from 'eslint-config-prettier'
import reactHooks from 'eslint-plugin-react-hooks'
import globals from 'globals'
import tseslint from 'typescript-eslint'

const reactHooksRules =
  reactHooks.configs?.flat?.recommended?.rules ??
  reactHooks.configs?.['recommended-latest']?.rules ??
  reactHooks.configs?.recommended?.rules ??
  {}

export default tseslint.config(
  {
    ignores: [
      'dist/**',
      'node_modules/**',
      'target/**',
      'src-tauri/target/**',
      'src-tauri/gen/**',
      '.serena/**',
      '.remember/**',
    ],
  },
  js.configs.recommended,
  ...tseslint.configs.recommended,
  {
    files: ['**/*.{ts,tsx}'],
    languageOptions: {
      ecmaVersion: 'latest',
      sourceType: 'module',
      globals: {
        ...globals.browser,
        ...globals.es2022,
      },
      parserOptions: {
        parser: tseslint.parser,
      },
    },
    plugins: {
      'react-hooks': reactHooks,
    },
    rules: {
      ...reactHooksRules,
      'no-console': 'error',
      '@typescript-eslint/no-explicit-any': 'error',
      '@typescript-eslint/ban-ts-comment': [
        'error',
        {
          'ts-ignore': true,
          'ts-nocheck': true,
          'ts-expect-error': 'allow-with-description',
        },
      ],
      '@typescript-eslint/no-unused-vars': [
        'error',
        { argsIgnorePattern: '^_', varsIgnorePattern: '^_' },
      ],
    },
  },
  {
    files: ['src/**/*.{ts,tsx,js,jsx,mjs,mts}'],
    ignores: [
      'src/lib/ipc.ts',
      'src/lib/ipcOps.ts',
      'src/lib/ipcPlatform.ts',
      'src/lib/ipcFileOps.ts',
      'src/**/*.test.ts',
      'src/**/*.test.tsx',
      'src/**/*.test.js',
      'src/**/*.test.mjs',
    ],
    rules: {
      'no-restricted-imports': [
        'error',
        {
          patterns: [
            {
              group: ['@tauri-apps', '@tauri-apps/*'],
              message: '禁止业务代码直接导入 @tauri-apps/*，请统一经由 @/lib/ipc* 封装层调用。',
            },
          ],
          paths: [
            {
              name: '@tauri-apps/api/core',
              message: '禁止组件直接调用 Tauri invoke，请统一经由 @/lib/ipc 调用。',
            },
            {
              name: '@tauri-apps/api/event',
              message: '禁止组件直接订阅 Tauri 底层事件，请统一经由 @/lib/ipcOps 调用。',
            },
            {
              name: '@tauri-apps/api/webview',
              message: '禁止组件直接调用 Tauri Webview API，请统一经由 @/lib/ipc 调用。',
            },
            {
              name: '@tauri-apps/plugin-dialog',
              message: '禁止组件直接调用 Tauri dialog，请统一经由 @/lib/ipc 调用。',
            },
          ],
        },
      ],
    },
  },
  {
    files: ['scripts/**/*.mjs'],
    languageOptions: {
      ecmaVersion: 'latest',
      sourceType: 'module',
      globals: {
        ...globals.node,
      },
    },
  },
  prettierConfig,
)
