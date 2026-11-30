import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useEffect } from 'react';

const ocrStatusQueryKey = ['ocr-status'];

export function useGetOcrStatusQuery() {
  const queryClient = useQueryClient();

  const query = useQuery({
    queryKey: ocrStatusQueryKey,
    queryFn: () => window.api.getOcrStatus(),
  });

  useEffect(() => {
    return window.api.onOcrStatusChanged((status) => {
      queryClient.setQueryData(ocrStatusQueryKey, status);
    });
  }, [queryClient]);

  return query;
}
