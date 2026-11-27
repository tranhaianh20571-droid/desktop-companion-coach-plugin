import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { CoachView } from '@/coach/CoachView'
import '@/styles.css'

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <CoachView />
  </StrictMode>,
)
