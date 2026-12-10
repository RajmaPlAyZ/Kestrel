import * as monaco from 'monaco-editor'
import { loader } from '@monaco-editor/react'
import EditorWorker from 'monaco-editor/esm/vs/editor/editor.worker?worker'
import CssWorker from 'monaco-editor/esm/vs/language/css/css.worker?worker'
import HtmlWorker from 'monaco-editor/esm/vs/language/html/html.worker?worker'
import JsonWorker from 'monaco-editor/esm/vs/language/json/json.worker?worker'
import TypeScriptWorker from 'monaco-editor/esm/vs/language/typescript/ts.worker?worker'

self.MonacoEnvironment = {
  getWorker(_, language) {
    switch (language) {
      case 'css': case 'scss': case 'less': return new CssWorker()
      case 'html': case 'handlebars': case 'razor': return new HtmlWorker()
      case 'json': return new JsonWorker()
      case 'typescript': case 'javascript': return new TypeScriptWorker()
      default: return new EditorWorker()
    }
  },
}

loader.config({ monaco })
monaco.editor.defineTheme('kestrel', {
  base: 'vs-dark',
  inherit: true,
  rules: [],
  colors: {
    'editor.background': '#151619',
    'editorLineNumber.foreground': '#777b89',
    'editorLineNumber.activeForeground': '#a8b1c5',
    'editor.lineHighlightBackground': '#202229',
    'editor.selectionBackground': '#41446a',
    'scrollbarSlider.background': '#5a5d6b66',
    'scrollbarSlider.hoverBackground': '#73768899',
    'scrollbarSlider.activeBackground': '#84889eee',
  },
})

export const modelPath = (path: string) => monaco.Uri.file(path).toString()

export function modelLanguage(path: string) {
  return monaco.languages.getLanguages().find(language =>
    language.extensions?.some(ext => path.toLowerCase().endsWith(ext)),
  )?.id ?? 'plaintext'
}

export const fileModel = (path: string) => monaco.editor.getModel(monaco.Uri.file(path))
export const disposeModel = (path: string) => fileModel(path)?.dispose()
