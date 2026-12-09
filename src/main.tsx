import { createRoot } from 'react-dom/client'
import { App } from './App'
import '@xterm/xterm/css/xterm.css'
import './style.css'

// Cancel WebView's default menu while leaving app and editor handlers intact.
document.addEventListener('contextmenu', event => event.preventDefault(), true)

createRoot(document.getElementById('root')!).render(<App />)
