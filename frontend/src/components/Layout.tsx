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
        <div className="max-w-7xl mx-auto py-4 px-4 flex justify-between items-center">
          <Link to="/" className="text-2xl font-bold text-gray-900">
            FaultReport
          </Link>
          {onDisconnect && (
            <nav className="flex gap-6 text-blue-600">
              <Link to="/setup" className="hover:underline">
                Setup
              </Link>
              <button onClick={onDisconnect} className="hover:underline">
                Switch project
              </button>
            </nav>
          )}
        </div>
      </header>
      <main className="max-w-7xl mx-auto py-8 px-4">{children}</main>
    </div>
  );
}
