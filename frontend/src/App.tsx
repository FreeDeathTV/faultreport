import { useState } from 'react';
import { BrowserRouter, Navigate, Route, Routes } from 'react-router-dom';
import { clearConnection, loadConnection, saveConnection, type Connection } from './api/client';
import { Layout } from './components/Layout';
import { Connect } from './pages/Connect';
import { Dashboard } from './pages/Dashboard';
import { ErrorDetail } from './pages/ErrorDetail';
import { Setup } from './pages/Setup';

export default function App() {
  const [connection, setConnection] = useState(loadConnection);

  function connect(next: Connection) {
    saveConnection(next);
    setConnection(next);
  }

  function disconnect() {
    clearConnection();
    setConnection(null);
  }

  return (
    <BrowserRouter>
      <Layout onDisconnect={connection ? disconnect : undefined}>
        {connection ? (
          <Routes>
            <Route path="/" element={<Dashboard connection={connection} />} />
            <Route path="/errors/:errorId" element={<ErrorDetail connection={connection} />} />
            <Route path="/setup" element={<Setup connection={connection} />} />
            <Route path="*" element={<Navigate to="/" replace />} />
          </Routes>
        ) : (
          <Connect onConnect={connect} />
        )}
      </Layout>
    </BrowserRouter>
  );
}
