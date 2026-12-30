import type { ReactNode } from 'react';
import { Link } from 'react-router-dom';

interface LayoutProps {
  children: ReactNode;
  onDisconnect?: () => void;
}

export function Layout({ children, onDisconnect }: LayoutProps) {
  return (
    <div className="min-h-screen bg-gray-50">
      <header className="bg-white shadow">
        <div className="max-w-7xl mx-auto py-6 px-4 flex justify-between items-center">
          <Link to="/" className="text-3xl font-bold text-gray-900">
            FaultReport
          </Link>
          {onDisconnect && (
            <button onClick={onDisconnect} className="text-blue-600 hover:underline">
              Switch project
            </button>
          )}
        </div>
      </header>
      <main className="max-w-7xl mx-auto py-8 px-4">{children}</main>
    </div>
  );
}
