import { Link } from 'react-router-dom';
import type { ErrorSummary } from '../types';

const HEADINGS = ['Message', 'Count', 'First seen', 'Last seen'];

export function ErrorList({ errors }: { errors: ErrorSummary[] }) {
  return (
    <div className="overflow-x-auto bg-white rounded-lg shadow">
      <table className="min-w-full divide-y divide-gray-200 text-sm">
        <thead className="bg-gray-50">
          <tr>
            {HEADINGS.map((heading) => (
              <th key={heading} className="px-6 py-3 text-left font-medium text-gray-500">
                {heading}
              </th>
            ))}
          </tr>
        </thead>
        <tbody className="divide-y divide-gray-200 text-gray-600">
          {errors.map((error) => (
            <tr key={error.id} className="hover:bg-gray-50">
              <td className="px-6 py-4 max-w-md truncate">
                <Link to={`/errors/${error.id}`} className="font-medium text-blue-600 hover:underline">
                  {error.message}
                </Link>
              </td>
              <td className="px-6 py-4">{error.count}</td>
              <td className="px-6 py-4 whitespace-nowrap">
                {new Date(error.first_seen_at).toLocaleString()}
              </td>
              <td className="px-6 py-4 whitespace-nowrap">
                {new Date(error.last_seen_at).toLocaleString()}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
